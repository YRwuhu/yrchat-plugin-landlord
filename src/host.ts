import { createPluginClient, type PluginHostAdapter } from '@yrchat/plugin-sdk';
import { LandlordCard, LandlordSnapshot } from './types';

const PLUGIN_ID = 'dev.yrchat.landlord';
let mockState: LandlordSnapshot | null = null;
let mockLastPlay: LandlordCard[] = [];

function mockCard(id: number, rank: number, suit: string, color = 'black'): LandlordCard {
  return { id, rank, rank_label: String(rank), suit, color };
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
  if (operation === 'start_game') mockState = createMockGame();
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
  if (operation === 'play_cards') {
    const expectedTurn = Number(payload.expectedTurn);
    if (expectedTurn !== mockState.turn) throw new Error('[state_conflict] 牌局状态已经更新');
    const selected = new Set(Array.isArray(payload.cardIds) ? payload.cardIds.map(Number) : []);
    const played = mockState.user_hand.filter((card) => selected.has(card.id));
    const remaining = mockState.user_hand.filter((card) => !selected.has(card.id));
    mockLastPlay = played;
    mockState = {
      ...mockState,
      user_hand: remaining,
      last_player: 0,
      turn: mockState.turn + 1,
      winner: remaining.length === 0 ? 0 : null,
      players: mockState.players.map((player, index) => index === 0 ? { ...player, card_count: remaining.length } : player),
      player_actions: mockState.player_actions.map((action, index) => index === 0 ? { cards: played, passed: false, turn: mockState!.turn } : action),
      message: remaining.length === 0 ? '你获胜' : '电脑玩家不出，你获得新一轮出牌权',
    };
  }
  if (operation === 'pass') {
    const expectedTurn = Number(payload.expectedTurn);
    if (expectedTurn !== mockState.turn) throw new Error('[state_conflict] 牌局状态已经更新');
    mockState = { ...mockState, turn: mockState.turn + 1, message: '你选择不出' };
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
