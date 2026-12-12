import { createPluginClient, type PluginHostAdapter } from '@yrchat/plugin-sdk';
import { LandlordCard, LandlordSnapshot, SelectionPreview } from './types';

const PLUGIN_ID = 'dev.yrchat.landlord';
let mockState: LandlordSnapshot | null = null;
let mockLastPlay: LandlordCard[] = [];

const RANK_LABELS = ['', '', '', '3', '4', '5', '6', '7', '8', '9', '10', 'J', 'Q', 'K', 'A', '2', '小王', '大王'];

function mockCard(id: number, rank: number, suit: string, color = 'black'): LandlordCard {
  return { id, rank, rank_label: RANK_LABELS[rank] ?? String(rank), suit, color };
}

function createMockGame(): LandlordSnapshot {
  const suits = ['♠', '♥', '♣', '♦'];
  const hand = Array.from({ length: 17 }, (_, index) => mockCard(
    index,
    3 + Math.floor(index / 4),
    suits[index % suits.length],
    index % 2 === 1 ? 'red' : 'black',
  ));
  return {
    user_hand: hand,
    players: [
      { name: '你', card_count: 17, is_landlord: false, is_current: true, bid: null },
      { name: 'YRChat', card_count: 17, is_landlord: false, is_current: false, bid: 2 },
      { name: '电脑玩家', card_count: 17, is_landlord: false, is_current: false, bid: 0 },
    ],
    bottom_cards: [],
    current_player: 0,
    landlord: null,
    phase: 'bidding',
    bids: [null, 2, 0],
    highest_bid: 2,
    last_player: null,
    player_actions: [0, 1, 2].map(() => ({ cards: [], passed: false, turn: null })),
    can_pass: false,
    winner: null,
    message: '轮到你叫地主',
    turn: 1,
    character_comment: '这局先看看你的选择。',
    character_emotion: '正常',
    reaction_intensity: 'subtle',
  };
}

function invokeMock<T>(operation: string, payload: Record<string, unknown>): T {
  if (operation === 'profile') {
    return {
      name: 'YRChat',
      prompt: '',
      prompt_style: '',
      default_emotion: '正常',
      emotions: ['正常'],
      avatar: null,
    } as T;
  }
  if (operation === 'start_game') {
    mockState = createMockGame();
    mockLastPlay = [];
  }
  if (!mockState) throw new Error('尚未开始斗地主牌局');
  if (operation === 'get_state') return mockState as T;
  if (operation === 'hint') {
    if (mockLastPlay.length === 0) {
      const first = mockState.user_hand[0];
      if (!first) throw new Error('没有能压过上一手的牌，请选择不出');
      return [first.id] as T;
    }
    const highestRank = Math.max(...mockLastPlay.map((card) => card.rank));
    const playable = mockState.user_hand
      .filter((card) => card.rank > highestRank)
      .sort((a, b) => a.rank - b.rank);
    if (playable.length === 0) throw new Error('没有能压过上一手的牌，请选择不出');
    return [playable[0].id] as T;
  }
  if (operation === 'comment') {
    mockState = {
      ...mockState,
      character_comment: '哼，我可是高性能机器人，这局当然看得清清楚楚。',
      character_emotion: '自信',
      reaction_intensity: 'medium',
    };
    return mockState as T;
  }
  if (operation === 'bid') {
    const expectedTurn = Number(payload.expectedTurn);
    if (expectedTurn !== mockState.turn) throw new Error('[state_conflict] 牌局状态已经更新');
    const score = Number(payload.score);
    if (score > 0 && score <= mockState.highest_bid) throw new Error('叫分必须高于当前最高分');
    const bottomCards = [mockCard(60, 15, '♠'), mockCard(61, 16, '小王'), mockCard(62, 17, '大王', 'red')];
    const landlord = score > mockState.highest_bid ? 0 : 1;
    const userHand = landlord === 0 ? [...mockState.user_hand, ...bottomCards] : mockState.user_hand;
    mockState = {
      ...mockState,
      user_hand: userHand,
      bottom_cards: bottomCards,
      phase: 'playing',
      landlord,
      current_player: 0,
      bids: [score, 2, 0],
      highest_bid: score === 3 ? 3 : 2,
      turn: mockState.turn + 1,
      players: mockState.players.map((player, index) => ({
        ...player,
        bid: index === 0 ? score : player.bid,
        card_count: index === landlord ? player.card_count + 3 : player.card_count,
        is_landlord: index === landlord,
        is_current: index === 0,
      })),
      message: landlord === 0 ? '你成为地主，轮到你出牌' : 'YRChat 成为地主，电脑玩家不出，轮到你出牌',
    };
  }
  if (operation === 'classify') {
    const ids = Array.isArray(payload.cardIds) ? payload.cardIds.map(Number) : [];
    if (ids.length === 0) {
      return {
        valid: false,
        label: '',
        card_count: 0,
        playable: false,
        reason: '还没有选牌',
      } satisfies SelectionPreview as T;
    }
    const selected = new Set(ids);
    const cards = mockState.user_hand.filter((card) => selected.has(card.id));
    const ranks = [...new Set(cards.map((card) => card.rank))].sort((a, b) => a - b);
    const sameRank = ranks.length === 1;
    const straight = ranks.length === cards.length
      && cards.length >= 5
      && ranks[ranks.length - 1] <= 14
      && ranks.every((rank, index) => index === 0 || rank === ranks[index - 1] + 1);
    const valid = sameRank || straight;
    const name = cards.length === 1 ? '单张' : cards.length === 2 ? '对子' : cards.length === 3 ? '三张' : '炸弹';
    const highest = mockLastPlay.length > 0 ? Math.max(...mockLastPlay.map((card) => card.rank)) : 0;
    const playable = valid && !cards.some((card) => card.rank < highest);
    return {
      valid,
      label: sameRank ? `${name} ${cards.length} 张` : straight ? `顺子 ${cards.length} 张` : '',
      card_count: cards.length,
      playable,
      reason: valid ? (playable ? '' : '这手牌压不过上一手') : '所选牌不是合法牌型',
    } satisfies SelectionPreview as T;
  }
  if (operation === 'play_cards') {
    const expectedTurn = Number(payload.expectedTurn);
    if (expectedTurn !== mockState.turn) throw new Error('[state_conflict] 牌局状态已经更新');
    const selected = new Set(Array.isArray(payload.cardIds) ? payload.cardIds.map(Number) : []);
    const played = mockState.user_hand.filter((card) => selected.has(card.id));
    const remaining = mockState.user_hand.filter((card) => !selected.has(card.id));
    const turn = mockState.turn;
    // Both opponents pass, so the user leads the next round and must play.
    mockLastPlay = [];
    mockState = {
      ...mockState,
      user_hand: remaining,
      last_player: 0,
      turn: turn + 1,
      can_pass: false,
      winner: remaining.length === 0 ? 0 : null,
      players: mockState.players.map((player, index) => index === 0 ? { ...player, card_count: remaining.length } : player),
      player_actions: [
        { cards: played, passed: false, turn },
        { cards: [], passed: true, turn },
        { cards: [], passed: true, turn },
      ],
      message: remaining.length === 0 ? '你获胜' : '电脑玩家不出，你获得新一轮出牌权',
    };
  }
  if (operation === 'pass') {
    const expectedTurn = Number(payload.expectedTurn);
    if (expectedTurn !== mockState.turn) throw new Error('[state_conflict] 牌局状态已经更新');
    if (!mockState.can_pass) throw new Error('当前必须出牌');
    const turn = mockState.turn;
    // YRChat answers with a card so the user has something to beat next.
    const answer = mockCard(90 + turn, 4 + (turn % 9), '♣');
    mockLastPlay = [answer];
    mockState = {
      ...mockState,
      turn: turn + 1,
      last_player: 1,
      can_pass: true,
      player_actions: [
        { cards: [], passed: true, turn },
        { cards: [answer], passed: false, turn },
        { cards: [], passed: true, turn },
      ],
      message: '你选择不出，YRChat 出了一张牌，轮到你',
    };
  }
  return mockState as T;
}

const previewHost: PluginHostAdapter = {
  async invoke<T>(operation: string, payload: Record<string, unknown>): Promise<T> {
    return invokeMock<T>(operation, payload);
  },
  async close(): Promise<void> {},
};

const host = createPluginClient(PLUGIN_ID, { fallback: previewHost });

export async function invokePlugin<T>(operation: string, payload: Record<string, unknown> = {}): Promise<T> {
  return host.invoke<T>(operation, payload);
}

export async function closePluginWindow(): Promise<void> {
  await host.close();
}

export async function publishDialogMessage(text: string, emotion = '正常'): Promise<void> {
  await host.publishMessage(text, emotion);
}
