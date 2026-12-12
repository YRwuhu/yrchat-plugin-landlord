import { memo, StrictMode, useEffect, useRef, useState } from 'react';
import ReactDOM from 'react-dom/client';
import { Crown, Lightbulb, Play, RotateCcw, SkipForward, X } from 'lucide-react';
import { closePluginWindow, invokePlugin, publishDialogMessage } from './host';
import { LandlordCard, LandlordSnapshot, SelectionPreview } from './types';
import './theme.css';
import './styles.css';

const USER_INDEX = 0;
const SCORE_STORAGE_KEY = 'yrchat.landlord.score.v1';

type PendingAction = 'starting' | 'bidding' | 'playing' | 'passing' | 'hinting' | null;

interface ScoreRecord {
  wins: number;
  losses: number;
}

interface TachieAsset {
  data_url: string;
  width: number;
  height: number;
  size_pct: number;
}

interface CharacterProfile {
  name: string;
  prompt: string;
  prompt_style: string;
  default_emotion: string;
  emotions: string[];
  avatar: TachieAsset | null;
}

const FRIENDLY_ERRORS: Record<string, string> = {
  所选牌不构成合法牌型: '所选牌不是合法牌型',
  所选牌无法压过上一手: '这手牌压不过上一手',
  当前必须出牌: '这一轮由你先出，必须出牌',
};

function isMissingGameError(reason: unknown) {
  return String(reason).includes('尚未开始斗地主牌局');
}

function pluginErrorMessage(reason: unknown) {
  const message = String(reason).replace(/^Error:\s*/, '').trim();
  if (message.includes('Plugin execution failed') || message.includes('Plugin runtime failed')) {
    return '插件运行失败，请重新开始本局';
  }
  const friendly = Object.entries(FRIENDLY_ERRORS).find(([source]) => message.includes(source));
  return friendly ? friendly[1] : message;
}

function loadScore(): ScoreRecord {
  try {
    const stored = window.localStorage.getItem(SCORE_STORAGE_KEY);
    if (!stored) return { wins: 0, losses: 0 };
    const parsed = JSON.parse(stored) as Partial<ScoreRecord>;
    return {
      wins: typeof parsed.wins === 'number' ? parsed.wins : 0,
      losses: typeof parsed.losses === 'number' ? parsed.losses : 0,
    };
  } catch {
    return { wins: 0, losses: 0 };
  }
}

const CardFace = memo(
  function CardFace({ card, compact = false }: { card: LandlordCard; compact?: boolean }) {
    const joker = card.rank >= 16;
    const corner = joker ? card.rank_label.slice(0, 1) : card.rank_label;
    return (
      <span className={`ll-card-face ${card.color}${joker ? ' joker' : ''}${compact ? ' compact' : ''}`}>
        <span className="ll-card-corner">
          <b>{corner}</b>
          {!joker && <i>{card.suit}</i>}
        </span>
        <span className="ll-card-pip">{joker ? '王' : card.suit}</span>
      </span>
    );
  },
  // Snapshots rebuild card objects on every turn; compare the rendered fields
  // so unchanged cards are skipped during re-renders.
  (previous, next) =>
    previous.card.id === next.card.id
    && previous.card.rank === next.card.rank
    && previous.card.rank_label === next.card.rank_label
    && previous.card.suit === next.card.suit
    && previous.card.color === next.card.color
    && previous.compact === next.compact,
);

export default function LandlordApp() {
  const [game, setGame] = useState<LandlordSnapshot | null>(null);
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [preview, setPreview] = useState<SelectionPreview | null>(null);
  const [pendingAction, setPendingAction] = useState<PendingAction>(null);
  const [error, setError] = useState('');
  const [characterImage, setCharacterImage] = useState('');
  const [score, setScore] = useState<ScoreRecord>(loadScore);
  const profileRef = useRef<CharacterProfile | null>(null);
  const profilePromiseRef = useRef<Promise<CharacterProfile> | null>(null);
  const commentTurnsRef = useRef<Set<string>>(new Set());
  const commentTimerRef = useRef<number | null>(null);
  const actionLockRef = useRef<PendingAction>(null);
  const mountedRef = useRef(true);
  const gameVersionRef = useRef(0);
  const previewSeqRef = useRef(0);
  const scoreRef = useRef<ScoreRecord>(score);
  const scoredGameRef = useRef('');

  const beginAction = (action: Exclude<PendingAction, null>) => {
    if (actionLockRef.current !== null) return false;
    actionLockRef.current = action;
    setPendingAction(action);
    return true;
  };

  const endAction = (action: Exclude<PendingAction, null>) => {
    if (actionLockRef.current !== action) return;
    actionLockRef.current = null;
    if (mountedRef.current) setPendingAction(null);
  };

  const requestCharacterComment = async (snapshot: LandlordSnapshot) => {
    const generation = gameVersionRef.current;
    const commentKey = `${generation}:${snapshot.turn}`;
    if (commentTurnsRef.current.has(commentKey)) return;
    commentTurnsRef.current.add(commentKey);
    if (commentTimerRef.current !== null) window.clearTimeout(commentTimerRef.current);
    commentTimerRef.current = window.setTimeout(() => {
      commentTimerRef.current = null;
      void fireCharacterComment(snapshot, generation);
    }, 250);
  };

  const fireCharacterComment = async (snapshot: LandlordSnapshot, generation: number) => {
    const commentKey = `${generation}:${snapshot.turn}`;
    try {
      const next = await invokePlugin<LandlordSnapshot>('comment');
      if (!mountedRef.current || generation !== gameVersionRef.current) return;
      setGame((current) => (
        generation === gameVersionRef.current && current && next.turn >= current.turn
          ? next
          : current
      ));
      if (next.turn === snapshot.turn && next.character_comment) {
        void publishDialogMessage(next.character_comment, next.character_emotion || '正常')
          .catch((reason) => console.error('Unable to publish landlord character comment', reason));
      }
    } catch (reason) {
      commentTurnsRef.current.delete(commentKey);
      console.error('Unable to generate landlord character comment', reason);
    }
  };

  const invalidateCharacterComments = () => {
    commentTurnsRef.current.clear();
    if (commentTimerRef.current !== null) {
      window.clearTimeout(commentTimerRef.current);
      commentTimerRef.current = null;
    }
  };

  const syncGame = async () => {
    let current: LandlordSnapshot;
    try {
      current = await invokePlugin<LandlordSnapshot>('get_state');
    } catch (reason) {
      if (!isMissingGameError(reason)) throw reason;
      invalidateCharacterComments();
      gameVersionRef.current += 1;
      const seed = crypto.getRandomValues(new Uint32Array(2));
      current = await invokePlugin<LandlordSnapshot>('start_game', {
        seedHigh: seed[0],
        seedLow: seed[1],
      });
    }
    if (mountedRef.current) {
      setGame(current);
      setSelected(new Set());
      setError('');
      void requestCharacterComment(current);
    }
    return current;
  };

  const loadProfile = async (emotion?: string) => {
    if (!emotion && profileRef.current) return profileRef.current;
    if (!emotion && profilePromiseRef.current) return profilePromiseRef.current;
    const request = invokePlugin<CharacterProfile>('profile', { emotion: emotion || '正常' });
    if (!emotion) profilePromiseRef.current = request;
    try {
      const profile = await request;
      profileRef.current = profile;
      if (mountedRef.current) setCharacterImage(profile.avatar?.data_url || '');
      return profile;
    } finally {
      if (!emotion) profilePromiseRef.current = null;
    }
  };

  const startGame = async () => {
    if (!beginAction('starting')) return;
    setError('');
    try {
      invalidateCharacterComments();
      gameVersionRef.current += 1;
      const seed = crypto.getRandomValues(new Uint32Array(2));
      const next = await invokePlugin<LandlordSnapshot>('start_game', {
        seedHigh: seed[0],
        seedLow: seed[1],
      });
      if (mountedRef.current) {
        setGame(next);
        setSelected(new Set());
        void loadProfile().catch(() => undefined);
        void requestCharacterComment(next);
      }
    } catch (reason) {
      if (mountedRef.current) setError(`开始牌局失败：${pluginErrorMessage(reason)}`);
    } finally {
      endAction('starting');
    }
  };

  const recoverMissingGame = async () => {
    try {
      return await syncGame();
    } catch (reason) {
      if (mountedRef.current) setError(`恢复牌局失败：${pluginErrorMessage(reason)}`);
      return null;
    }
  };

  const submitBid = async (bidScore: number, snapshot: LandlordSnapshot) => {
    const next = await invokePlugin<LandlordSnapshot>('bid', { score: bidScore, expectedTurn: snapshot.turn });
    if (mountedRef.current) {
      setGame(next);
      setSelected(new Set());
      setError('');
      void requestCharacterComment(next);
    }
  };

  useEffect(() => {
    mountedRef.current = true;
    (async () => {
      try {
        const version = gameVersionRef.current;
        const existing = await invokePlugin<LandlordSnapshot>('get_state');
        // Discard the restored snapshot when a newer game was started meanwhile.
        if (mountedRef.current && version === gameVersionRef.current) {
          setGame(existing);
          void loadProfile().catch(() => undefined);
        }
      } catch {
        // A missing game is the expected initial state.
      }
    })();
    return () => {
      mountedRef.current = false;
      actionLockRef.current = null;
      if (commentTimerRef.current !== null) window.clearTimeout(commentTimerRef.current);
    };
  }, []);

  // The combo preview is read-only on the Rust side; a stale answer must never
  // overwrite a newer selection, so every request carries a sequence number.
  useEffect(() => {
    const sequence = previewSeqRef.current + 1;
    previewSeqRef.current = sequence;
    if (selected.size === 0) {
      setPreview(null);
      return;
    }
    (async () => {
      try {
        const next = await invokePlugin<SelectionPreview>('classify', { cardIds: [...selected] });
        if (mountedRef.current && sequence === previewSeqRef.current) setPreview(next);
      } catch {
        if (mountedRef.current && sequence === previewSeqRef.current) setPreview(null);
      }
    })();
  }, [selected]);

  // A finished game is counted once, keyed by the game version and final turn.
  useEffect(() => {
    if (!game || game.winner === null) return;
    const key = `${gameVersionRef.current}:${game.turn}`;
    if (scoredGameRef.current === key) return;
    scoredGameRef.current = key;
    const userIsLandlord = game.players[USER_INDEX].is_landlord;
    const winnerIsLandlord = game.players[game.winner].is_landlord;
    const won = userIsLandlord === winnerIsLandlord;
    const next: ScoreRecord = {
      wins: scoreRef.current.wins + (won ? 1 : 0),
      losses: scoreRef.current.losses + (won ? 0 : 1),
    };
    scoreRef.current = next;
    setScore(next);
    try {
      window.localStorage.setItem(SCORE_STORAGE_KEY, JSON.stringify(next));
    } catch {
      // Score persistence is best-effort.
    }
  }, [game]);

  const closeWindow = async () => {
    try {
      await closePluginWindow();
    } catch (reason) {
      if (mountedRef.current) setError(`关闭窗口失败：${String(reason)}`);
    }
  };

  const toggleCard = (id: number) => {
    if (!game || game.current_player !== USER_INDEX || game.winner !== null || pendingAction !== null) return;
    setSelected((current) => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
    setError('');
  };

  const playCards = async () => {
    if (!game || selected.size === 0 || !beginAction('playing')) return;
    setError('');
    try {
      const next = await invokePlugin<LandlordSnapshot>('play_cards', {
        cardIds: [...selected],
        expectedTurn: game.turn,
      });
      if (mountedRef.current) {
        setGame(next);
        setSelected(new Set());
        void requestCharacterComment(next);
      }
    } catch (reason) {
      const message = pluginErrorMessage(reason);
      if (isMissingGameError(reason)) {
        await recoverMissingGame();
      } else if (message.includes('[state_conflict]')) {
        try {
          const recovered = await syncGame();
          if (recovered && recovered.current_player === USER_INDEX) {
            const next = await invokePlugin<LandlordSnapshot>('play_cards', {
              cardIds: [...selected],
              expectedTurn: recovered.turn,
            });
            if (mountedRef.current) {
              setGame(next);
              setSelected(new Set());
              void requestCharacterComment(next);
            }
          }
        } catch (syncReason) {
          if (mountedRef.current) setError(`同步牌局失败：${String(syncReason)}`);
        }
      } else if (mountedRef.current) {
        setError(message);
      }
    } finally {
      endAction('playing');
    }
  };

  const bidLandlord = async (bidScore: number) => {
    if (
      !game
      || game.phase !== 'bidding'
      || game.current_player !== USER_INDEX
      || !beginAction('bidding')
    ) return;
    setError('');
    try {
      await submitBid(bidScore, game);
    } catch (reason) {
      const message = pluginErrorMessage(reason);
      if (isMissingGameError(reason)) {
        const recovered = await recoverMissingGame();
        if (
          recovered
          && recovered.phase === 'bidding'
          && recovered.current_player === USER_INDEX
          && (bidScore === 0 || bidScore > recovered.highest_bid)
        ) {
          try {
            await submitBid(bidScore, recovered);
          } catch (replayReason) {
            if (mountedRef.current) setError(pluginErrorMessage(replayReason));
          }
        }
      } else if (message.includes('[state_conflict]')) {
        try {
          await syncGame();
          if (mountedRef.current) setError('');
        } catch (syncReason) {
          if (mountedRef.current) setError(`同步牌局失败：${String(syncReason)}`);
        }
      } else if (mountedRef.current) {
        setError(message);
      }
    } finally {
      endAction('bidding');
    }
  };

  const passTurn = async () => {
    if (!game) return;
    if (!game.can_pass) {
      setError('当前你拥有出牌权，必须出牌');
      return;
    }
    if (!beginAction('passing')) return;
    setError('');
    try {
      const next = await invokePlugin<LandlordSnapshot>('pass', { expectedTurn: game.turn });
      if (mountedRef.current) {
        setGame(next);
        setSelected(new Set());
        void requestCharacterComment(next);
      }
    } catch (reason) {
      const message = pluginErrorMessage(reason);
      if (isMissingGameError(reason)) {
        await recoverMissingGame();
      } else if (message.includes('[state_conflict]')) {
        try {
          const recovered = await syncGame();
          if (recovered && recovered.can_pass && recovered.current_player === USER_INDEX) {
            const next = await invokePlugin<LandlordSnapshot>('pass', { expectedTurn: recovered.turn });
            if (mountedRef.current) {
              setGame(next);
              setSelected(new Set());
              void requestCharacterComment(next);
            }
          }
        } catch (syncReason) {
          if (mountedRef.current) setError(`同步牌局失败：${String(syncReason)}`);
        }
      } else if (mountedRef.current) {
        setError(message);
      }
    } finally {
      endAction('passing');
    }
  };

  const showHint = async () => {
    if (!game) return;
    if (!beginAction('hinting')) return;
    setError('');
    try {
      const ids = await invokePlugin<number[]>('hint');
      if (mountedRef.current) setSelected(new Set(ids));
    } catch (reason) {
      if (isMissingGameError(reason)) {
        await recoverMissingGame();
      } else if (mountedRef.current) {
        setSelected(new Set());
        setError(pluginErrorMessage(reason));
      }
    } finally {
      endAction('hinting');
    }
  };

  if (!game) {
    return (
      <main className="yr-app ll-app">
        <header className="yr-header">
          <div className="yr-title">
            <h1>斗地主</h1>
            <span className="yr-subtitle">与 YRChat 同桌</span>
          </div>
          <div className="yr-header-meta">
            <button className="yr-icon-btn" type="button" onClick={() => void closeWindow()} aria-label="关闭">
              <X size={16} aria-hidden="true" />
            </button>
          </div>
        </header>
        <section className="ll-welcome">
          <div className="yr-modal-card ll-welcome-card">
            <h1>斗地主</h1>
            <p>叫地主、出牌，和 YRChat 与电脑玩家同桌对局</p>
            <button className="yr-btn primary block" type="button" onClick={() => void startGame()} disabled={pendingAction === 'starting'}>
              <Play size={16} fill="currentColor" aria-hidden="true" />
              <span>
                {pendingAction === 'starting'
                  ? <>正在发牌<span className="yr-dots"><i /><i /><i /></span></>
                  : '开始游戏'}
              </span>
            </button>
            {error && <div className="yr-error" role="alert">{error}</div>}
          </div>
        </section>
      </main>
    );
  }

  const bidding = game.phase === 'bidding';
  const userTurn = !bidding && game.current_player === USER_INDEX && game.winner === null;
  const userBidding = bidding && game.current_player === USER_INDEX;
  const winner = game.winner === null ? null : game.players[game.winner];
  const currentPlayerName = game.players[game.current_player]?.name ?? '其他玩家';
  const gameplayPending = pendingAction === 'playing' || pendingAction === 'passing' || pendingAction === 'hinting';
  const previewText = !preview
    ? '选好牌后就可以出牌'
    : preview.valid
      ? preview.playable ? `${preview.label}，可以出` : `${preview.label}，${preview.reason}`
      : preview.reason;
  const previewState = preview ? (preview.playable ? 'good' : 'warn') : '';

  return (
    <main className="yr-app ll-app">
      <header className="yr-header">
        <div className="yr-title">
          <h1>斗地主</h1>
          <span className="yr-subtitle">与 YRChat 同桌</span>
        </div>
        <div className="yr-header-meta">
          <div className="ll-bottom-cards" aria-label="地主底牌">
            <span>底牌</span>
            {bidding ? (
              <div className="ll-hidden-cards" aria-label="等待叫地主后揭晓"><i /><i /><i /></div>
            ) : game.bottom_cards.map((card) => <CardFace key={card.id} card={card} compact />)}
          </div>
          <div className="yr-score" aria-label="战绩">
            <span className="yr-score-item">胜 <b>{score.wins}</b></span>
            <span className="yr-score-item">负 <b>{score.losses}</b></span>
          </div>
          <button className="yr-icon-btn" type="button" onClick={() => void closeWindow()} aria-label="关闭">
            <X size={16} aria-hidden="true" />
          </button>
        </div>
      </header>

      <section className="ll-table" aria-label="斗地主牌桌">
        {game.players.slice(1).map((player, offset) => {
          const index = offset + 1;
          return (
            <div key={player.name} className={`ll-player ll-player-${index} ${player.is_current ? 'current' : ''}`}>
              <div className={`ll-avatar ${index === 1 && characterImage ? 'has-image' : ''}`}>
                {index === 1 && characterImage ? <img src={characterImage} alt={`${player.name}的头像`} /> : player.name.slice(0, 1)}
              </div>
              <div className="ll-player-info">
                <strong>{player.name}</strong>
                <span>{player.card_count} 张</span>
                {player.bid !== null && <span className="ll-bid">{player.bid === 0 ? '不叫' : `${player.bid} 分`}</span>}
              </div>
              {player.is_landlord && <Crown className="ll-crown" size={16} fill="currentColor" aria-label="地主" />}
              {index === 1 && game.character_comment && (
                <div className={`ll-character-comment ${game.reaction_intensity}`} role="status">{game.character_comment}</div>
              )}
            </div>
          );
        })}

        <div className="ll-last-play">
          {bidding ? (
            <div className="ll-bidding-state">
              <span>叫地主</span>
              <strong>{game.highest_bid > 0 ? `当前最高 ${game.highest_bid} 分` : '等待第一位玩家叫分'}</strong>
            </div>
          ) : (
            <div className="ll-action-grid">
              {[1, 0, 2].map((index) => {
                const action = game.player_actions[index];
                return (
                  <div key={index} className={`ll-action ll-action-${index} ${action.turn === null ? 'empty' : ''}`}>
                    <span>{game.players[index].name}</span>
                    {action.passed ? (
                      <strong>不出</strong>
                    ) : action.cards.length > 0 ? (
                      <div className="ll-played-cards">
                        {action.cards.map((card) => <CardFace key={card.id} card={card} compact />)}
                      </div>
                    ) : (
                      <i>等待出牌</i>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </div>

        <div className={`ll-player ll-player-user ${userTurn ? 'current' : ''}`}>
          <div className="ll-avatar">你</div>
          <div className="ll-player-info">
            <strong>你</strong>
            <span>{game.user_hand.length} 张</span>
            {game.players[USER_INDEX].bid !== null && <span className="ll-bid">{game.players[USER_INDEX].bid === 0 ? '不叫' : `${game.players[USER_INDEX].bid} 分`}</span>}
          </div>
          {game.players[USER_INDEX].is_landlord && <Crown className="ll-crown" size={16} fill="currentColor" aria-label="地主" />}
        </div>

        <div className="ll-message" role="status">
          {pendingAction === 'bidding'
            ? <>正在提交叫分<span className="yr-dots"><i /><i /><i /></span></>
            : gameplayPending
              ? <>正在处理操作<span className="yr-dots"><i /><i /><i /></span></>
              : game.message}
        </div>
      </section>

      <section className="ll-hand-area">
        <div className="ll-hand" aria-label="你的手牌">
          {game.user_hand.map((card) => (
            <button
              key={card.id}
              className={`ll-card ${selected.has(card.id) ? 'selected' : ''}`}
              type="button"
              aria-label={`${card.suit}${card.rank_label}`}
              aria-pressed={selected.has(card.id)}
              onClick={() => toggleCard(card.id)}
              disabled={!userTurn || gameplayPending}
            >
              <CardFace card={card} />
            </button>
          ))}
        </div>
        <div className={`ll-preview ${previewState}`} role="status">{previewText}</div>
        <div className="ll-controls">
          {bidding ? (userBidding ? <>
            <button className="yr-btn" type="button" onClick={() => void bidLandlord(0)} disabled={pendingAction !== null}>不叫</button>
            {[1, 2, 3].map((bidScore) => (
              <button
                key={bidScore}
                className={`yr-btn ${bidScore === 3 ? 'primary' : ''}`}
                type="button"
                onClick={() => void bidLandlord(bidScore)}
                disabled={pendingAction !== null || bidScore <= game.highest_bid}
              >
                {bidScore} 分
              </button>
            ))}
          </> : <div className="ll-bid-waiting">等待 <strong>{currentPlayerName}</strong> 叫分</div>) : <>
          <button className="yr-btn" type="button" onClick={() => void showHint()} disabled={!userTurn || gameplayPending}>
            <Lightbulb size={16} aria-hidden="true" />提示
          </button>
          <button className="yr-btn" type="button" onClick={() => void passTurn()} disabled={!userTurn || gameplayPending}>
            <SkipForward size={16} aria-hidden="true" />不出
          </button>
          <button
            className="yr-btn primary"
            type="button"
            onClick={() => void playCards()}
            disabled={!userTurn || gameplayPending || selected.size === 0 || (preview !== null && !preview.playable)}
          >
            出牌
          </button>
          </>}
        </div>
        {error && <div className="yr-error" role="alert">{error}</div>}
      </section>

      {winner && (
        <div className="yr-modal" role="dialog" aria-label="牌局结果">
          <div className="yr-modal-card">
            <span className="yr-modal-kicker">{game.winner === USER_INDEX ? '本局胜利' : '本局结束'}</span>
            <h2>{winner.name}获胜</h2>
            <p>{winner.is_landlord ? '地主拿下了这一局' : '农民阵营成功合作'}</p>
            <div className="yr-modal-actions">
              <button className="yr-btn primary" type="button" onClick={() => void startGame()} disabled={pendingAction === 'starting'}>
                <RotateCcw size={16} aria-hidden="true" />再来一局
              </button>
              <button className="yr-btn" type="button" onClick={() => void closeWindow()}>
                <X size={16} aria-hidden="true" />关闭
              </button>
            </div>
          </div>
        </div>
      )}
    </main>
  );
}

document.body.className = 'landlord';
const root = document.getElementById('root');
if (!root) throw new Error('Missing plugin root element');
ReactDOM.createRoot(root).render(
  <StrictMode>
    <LandlordApp />
  </StrictMode>,
);
