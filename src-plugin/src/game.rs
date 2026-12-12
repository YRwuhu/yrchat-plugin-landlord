//! Deterministic Dou Dizhu rules, game state, and legal-move AI.

use serde::Serialize;
use std::collections::{BTreeMap, HashSet};

const USER: usize = 0;
const PLAYER_NAMES: [&str; 3] = ["你", "YRChat", "电脑玩家"];
const MAX_AI_STEPS: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Card {
    id: u8,
    rank: u8,
    suit: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ComboKind {
    Single,
    Pair,
    Triple,
    TripleSingle,
    TriplePair,
    Straight,
    PairStraight,
    Airplane,
    AirplaneSingles,
    AirplanePairs,
    FourSingles,
    FourPairs,
    Bomb,
    Rocket,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Combo {
    kind: ComboKind,
    primary_rank: u8,
    card_count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GamePhase {
    Bidding,
    Playing,
}

#[derive(Clone, Serialize)]
pub struct PublicCard {
    id: u8,
    rank: u8,
    rank_label: &'static str,
    suit: &'static str,
    color: &'static str,
}

#[derive(Clone, Serialize)]
pub struct PlayerView {
    name: String,
    card_count: usize,
    is_landlord: bool,
    is_current: bool,
    bid: Option<u8>,
}

#[derive(Clone, Serialize)]
pub struct PlayerActionView {
    cards: Vec<PublicCard>,
    passed: bool,
    turn: Option<u32>,
}

#[derive(Clone, Serialize)]
pub struct LandlordSnapshot {
    user_hand: Vec<PublicCard>,
    players: Vec<PlayerView>,
    bottom_cards: Vec<PublicCard>,
    current_player: usize,
    landlord: Option<usize>,
    phase: String,
    bids: Vec<Option<u8>>,
    highest_bid: u8,
    last_player: Option<usize>,
    player_actions: Vec<PlayerActionView>,
    can_pass: bool,
    winner: Option<usize>,
    message: String,
    turn: u32,
    character_comment: Option<String>,
    character_emotion: String,
    reaction_intensity: String,
}

/// Result of inspecting the cards the user has selected, without playing them.
#[derive(Clone, Serialize)]
pub struct SelectionPreview {
    pub valid: bool,
    pub label: String,
    pub card_count: usize,
    pub playable: bool,
    pub reason: String,
}

pub struct LandlordGame {
    hands: [Vec<Card>; 3],
    bottom_cards: Vec<Card>,
    landlord: Option<usize>,
    phase: GamePhase,
    bids: [Option<u8>; 3],
    highest_bid: u8,
    highest_bidder: Option<usize>,
    bid_turns: u8,
    current_player: usize,
    last_play: Vec<Card>,
    last_combo: Option<Combo>,
    last_player: Option<usize>,
    player_actions: [PlayerAction; 3],
    consecutive_passes: u8,
    winner: Option<usize>,
    message: String,
    turn: u32,
    character_name: String,
    character_comment: Option<String>,
    character_emotion: String,
    reaction_intensity: String,
    recent_events: Vec<String>,
}

#[derive(Default)]
struct PlayerAction {
    cards: Vec<Card>,
    passed: bool,
    turn: Option<u32>,
}

impl LandlordGame {
    pub fn new() -> Self {
        Self::new_with_name_and_seed("YRChat".to_string(), 0x5952_4348_4154)
    }

    pub fn new_with_name_and_seed(character_name: String, seed: u64) -> Self {
        let mut deck = build_deck();
        let mut random = PluginRandom::new(seed);
        random.shuffle(&mut deck);
        let dealer = random.next_usize(3);
        let bottom_cards = deck.split_off(51);
        let mut hands: [Vec<Card>; 3] = std::array::from_fn(|_| Vec::with_capacity(20));
        for (index, card) in deck.into_iter().enumerate() {
            hands[index % 3].push(card);
        }
        for hand in &mut hands {
            sort_cards(hand);
        }
        let mut game = Self {
            hands,
            bottom_cards,
            landlord: None,
            phase: GamePhase::Bidding,
            bids: [None; 3],
            highest_bid: 0,
            highest_bidder: None,
            bid_turns: 0,
            current_player: dealer,
            last_play: Vec::new(),
            last_combo: None,
            last_player: None,
            player_actions: std::array::from_fn(|_| PlayerAction::default()),
            consecutive_passes: 0,
            winner: None,
            message: String::new(),
            turn: 1,
            character_name: if character_name.trim().is_empty() {
                "YRChat".to_string()
            } else {
                character_name
            },
            character_comment: None,
            character_emotion: "正常".to_string(),
            reaction_intensity: "subtle".to_string(),
            recent_events: Vec::new(),
        };
        game.message = format!("{}先叫地主", game.player_name(dealer));
        // A fresh game cannot exceed the AI step limit: bidding and first plays
        // always return control to the user within MAX_AI_STEPS moves.
        let _ = game.run_ai_turns();
        game
    }

    fn player_name(&self, player: usize) -> &str {
        if player == 1 {
            &self.character_name
        } else {
            PLAYER_NAMES[player]
        }
    }

    fn scene_player_label(&self, player: usize) -> String {
        match player {
            0 => "座位0【用户】".to_string(),
            1 => format!("座位1【角色本人：{}】", self.character_name),
            _ => "座位2【电脑玩家】".to_string(),
        }
    }

    pub fn snapshot(&self) -> LandlordSnapshot {
        LandlordSnapshot {
            user_hand: self.hands[USER].iter().copied().map(public_card).collect(),
            players: (0..3)
                .map(|index| PlayerView {
                    name: self.player_name(index).to_string(),
                    card_count: self.hands[index].len(),
                    is_landlord: self.landlord == Some(index),
                    is_current: index == self.current_player && self.winner.is_none(),
                    bid: self.bids[index],
                })
                .collect(),
            bottom_cards: if self.phase == GamePhase::Playing {
                self.bottom_cards.iter().copied().map(public_card).collect()
            } else {
                Vec::new()
            },
            current_player: self.current_player,
            landlord: self.landlord,
            phase: match self.phase {
                GamePhase::Bidding => "bidding",
                GamePhase::Playing => "playing",
            }
            .into(),
            bids: self.bids.to_vec(),
            highest_bid: self.highest_bid,
            last_player: self.last_player,
            player_actions: self
                .player_actions
                .iter()
                .map(|action| PlayerActionView {
                    cards: action.cards.iter().copied().map(public_card).collect(),
                    passed: action.passed,
                    turn: action.turn,
                })
                .collect(),
            can_pass: self.can_pass(USER),
            winner: self.winner,
            message: self.message.clone(),
            turn: self.turn,
            character_comment: self.character_comment.clone(),
            character_emotion: self.character_emotion.clone(),
            reaction_intensity: self.reaction_intensity.clone(),
        }
    }

    pub fn turn_id(&self) -> u32 {
        self.turn
    }

    pub fn character_comment(&self) -> Option<&str> {
        self.character_comment.as_deref()
    }

    pub fn reaction_intensity(&self) -> &str {
        &self.reaction_intensity
    }

    pub fn set_character_reaction(
        &mut self,
        turn: u32,
        comment: String,
        emotion: String,
        intensity: String,
    ) -> bool {
        if self.turn == turn {
            self.character_comment = Some(comment);
            self.character_emotion = emotion;
            self.reaction_intensity = intensity;
            return true;
        }
        false
    }

    pub fn scene_summary(&self) -> String {
        let role = match self.landlord {
            Some(1) => "地主",
            Some(_) => "农民",
            // Bidding is still open: the character cannot know its side yet.
            None => "尚未确定，仍在叫地主阶段，叫到最高分的玩家将成为地主",
        };
        let last_action = if self.last_play.is_empty() {
            self.message.clone()
        } else {
            let combo = self
                .last_combo
                .as_ref()
                .map(combo_description)
                .unwrap_or_else(|| format!("{}张牌", self.last_play.len()));
            let cards = self
                .last_play
                .iter()
                .map(|card| {
                    format!(
                        "{}{}",
                        SUIT_LABELS[card.suit as usize], RANK_LABELS[card.rank as usize]
                    )
                })
                .collect::<Vec<_>>()
                .join(" ");
            let player = self
                .last_player
                .map(|player| self.scene_player_label(player))
                .unwrap_or_else(|| "未知座位".to_string());
            format!("{player}刚打出{combo}，公开牌面：{cards}")
        };
        let landlord_name = self
            .landlord
            .map(|player| self.scene_player_label(player))
            .unwrap_or_else(|| "尚未确定".to_string());
        let current_name = if self.winner.is_some() {
            "牌局已结束".to_string()
        } else {
            self.scene_player_label(self.current_player)
        };
        let outcome = self
            .winner
            .map(|winner| {
                let character_won = self.same_team(1, winner);
                format!(
                    "{}获胜；角色阵营{}",
                    self.scene_player_label(winner),
                    if character_won { "获胜" } else { "失败" }
                )
            })
            .unwrap_or_else(|| "尚未分出胜负".to_string());
        let events = if self.recent_events.is_empty() {
            "无".to_string()
        } else {
            self.recent_events.join("\n")
        };
        format!(
            "座位映射：座位0=用户；座位1=你本人（角色：{}）；座位2=电脑玩家。以下动作的座位号是唯一的出牌者标识，必须照录归属。牌面只会出现在公开动作中；所有手牌具体内容都对你隐藏，剩余张数不能用来推断牌面。\n角色身份：{role}\n地主：{landlord_name}\n角色剩余手牌：{}张\n用户剩余手牌：{}张\n电脑玩家剩余手牌：{}张\n当前行动者：{current_name}\n胜负结果：{outcome}\n最后公开动作：{last_action}\n本轮完整事件（每条动作均显式标明出牌座位和公开牌面）：\n{events}\n当前轮次：{}",
            self.character_name,
            self.hands[1].len(), self.hands[0].len(), self.hands[2].len(), self.turn
        )
    }

    fn same_team(&self, first: usize, second: usize) -> bool {
        self.landlord
            .is_some_and(|landlord| (first == landlord) == (second == landlord))
    }

    pub fn play_user_cards(
        &mut self,
        card_ids: &[u8],
        expected_turn: Option<u32>,
    ) -> Result<(), String> {
        if expected_turn.is_some_and(|turn| turn != self.turn) {
            return Err("[state_conflict] 牌局状态已经更新".into());
        }
        self.ensure_user_turn()?;
        self.recent_events.clear();
        if card_ids.is_empty() {
            return Err("请选择要出的牌".into());
        }
        let selected = select_cards(&self.hands[USER], card_ids)?;
        let combo = classify(&selected).ok_or_else(|| "所选牌不构成合法牌型".to_string())?;
        if !self.can_beat(&combo) {
            return Err("所选牌无法压过上一手".into());
        }
        self.apply_play(USER, selected, combo);
        self.run_ai_turns()?;
        Ok(())
    }

    pub fn bid_user(&mut self, score: u8, expected_turn: Option<u32>) -> Result<(), String> {
        if expected_turn.is_some_and(|turn| turn != self.turn) {
            return Err("[state_conflict] 牌局状态已经更新".into());
        }
        if self.phase != GamePhase::Bidding {
            return Err("[state_conflict] 叫地主阶段已经结束".into());
        }
        if self.current_player != USER {
            return Err("[state_conflict] 还没有轮到你叫地主".into());
        }
        self.validate_bid(score)?;
        self.recent_events.clear();
        self.apply_bid(USER, score);
        self.run_ai_turns()?;
        Ok(())
    }

    pub fn pass_user(&mut self, expected_turn: Option<u32>) -> Result<(), String> {
        if expected_turn.is_some_and(|turn| turn != self.turn) {
            return Err("[state_conflict] 牌局状态已经更新".into());
        }
        self.ensure_user_turn()?;
        if !self.can_pass(USER) {
            return Err("当前必须出牌".into());
        }
        self.recent_events.clear();
        self.apply_pass(USER);
        self.run_ai_turns()?;
        Ok(())
    }

    /// Describes the selected cards without mutating any state.
    pub fn describe_selection(&self, card_ids: &[u8]) -> SelectionPreview {
        if card_ids.is_empty() {
            return SelectionPreview {
                valid: false,
                label: String::new(),
                card_count: 0,
                playable: false,
                reason: "还没有选牌".to_string(),
            };
        }
        let selected = match select_cards(&self.hands[USER], card_ids) {
            Ok(selected) => selected,
            Err(_) => {
                return SelectionPreview {
                    valid: false,
                    label: String::new(),
                    card_count: 0,
                    playable: false,
                    reason: "选择中包含不属于你的牌".to_string(),
                };
            }
        };
        let Some(combo) = classify(&selected) else {
            return SelectionPreview {
                valid: false,
                label: String::new(),
                card_count: selected.len(),
                playable: false,
                reason: "所选牌不是合法牌型".to_string(),
            };
        };
        let reason = if self.winner.is_some() {
            "本局已经结束"
        } else if self.phase != GamePhase::Playing {
            "请先完成叫地主"
        } else if self.current_player != USER {
            "还没轮到你"
        } else if !self.can_beat(&combo) {
            "这手牌压不过上一手"
        } else {
            ""
        };
        SelectionPreview {
            valid: true,
            label: combo_description(&combo),
            card_count: selected.len(),
            playable: reason.is_empty(),
            reason: reason.to_string(),
        }
    }

    pub fn hint(&self) -> Result<Vec<u8>, String> {
        self.ensure_user_turn()?;
        find_play(&self.hands[USER], self.last_combo.as_ref())
            .map(|cards| cards.into_iter().map(|card| card.id).collect())
            .ok_or_else(|| "没有能压过上一手的牌，请选择不出".to_string())
    }

    pub fn settle_ai_turns(&mut self) -> Result<(), String> {
        self.run_ai_turns()
    }

    fn ensure_user_turn(&self) -> Result<(), String> {
        if self.winner.is_some() {
            return Err("本局已经结束".into());
        }
        if self.current_player != USER {
            return Err("还没有轮到你".into());
        }
        if self.phase != GamePhase::Playing {
            return Err("请先完成叫地主".into());
        }
        Ok(())
    }

    fn can_pass(&self, player: usize) -> bool {
        self.phase == GamePhase::Playing
            && self.winner.is_none()
            && self.last_combo.is_some()
            && self.last_player != Some(player)
    }

    fn can_beat(&self, combo: &Combo) -> bool {
        self.last_combo
            .as_ref()
            .map(|previous| beats(combo, previous))
            .unwrap_or(true)
    }

    fn apply_play(&mut self, player: usize, cards: Vec<Card>, combo: Combo) {
        let combo_text = combo_description(&combo);
        let previous_player = self.last_player;
        let remaining = self.hands[player].len() - cards.len();
        let opponent_danger = self.landlord.is_some_and(|_| {
            (0..3).any(|other| {
                other != 1 && !self.same_team(1, other) && self.hands[other].len() <= 2
            })
        });
        let comment = if player == 1 {
            Some(comment_for_combo(&combo, remaining, opponent_danger))
        } else {
            None
        };
        let ids: HashSet<u8> = cards.iter().map(|card| card.id).collect();
        self.hands[player].retain(|card| !ids.contains(&card.id));
        self.last_play = cards;
        self.last_combo = Some(combo);
        self.last_player = Some(player);
        self.player_actions[player] = PlayerAction {
            cards: self.last_play.clone(),
            passed: false,
            turn: Some(self.turn),
        };
        self.consecutive_passes = 0;
        let pressure = previous_player
            .filter(|previous| *previous != player)
            .map(|previous| format!("，压过了{}", self.scene_player_label(previous)))
            .unwrap_or_default();
        let card_labels = self
            .last_play
            .iter()
            .map(|card| {
                format!(
                    "{}{}",
                    SUIT_LABELS[card.suit as usize], RANK_LABELS[card.rank as usize]
                )
            })
            .collect::<Vec<_>>()
            .join(" ");
        self.recent_events.push(format!(
            "动作=出牌；出牌座位={}；牌型={}；公开牌面={}{}；该座位剩余{}张",
            self.scene_player_label(player),
            combo_text,
            card_labels,
            pressure,
            remaining
        ));
        self.message = if let Some(comment) = comment {
            self.character_comment = Some(comment.to_string());
            format!("{}：{}", self.player_name(player), comment)
        } else {
            format!("{}出牌", self.player_name(player))
        };
        if self.hands[player].is_empty() {
            self.winner = Some(player);
            self.message = format!("{}获胜", self.player_name(player));
            let character_won = self.same_team(1, player);
            self.character_comment = Some(
                if character_won {
                    if player == 1 {
                        "结束了，这局是我赢了"
                    } else {
                        "赢下来了，这局配合得不错"
                    }
                } else {
                    "输了，这局判断得不够好"
                }
                .to_string(),
            );
            self.reaction_intensity = "strong".to_string();
            self.recent_events.push(format!(
                "牌局结束：{}获胜，角色阵营{}",
                self.scene_player_label(player),
                if character_won { "获胜" } else { "失败" }
            ));
            return;
        }
        self.advance_turn();
    }

    fn apply_pass(&mut self, player: usize) {
        self.consecutive_passes += 1;
        self.player_actions[player] = PlayerAction {
            cards: Vec::new(),
            passed: true,
            turn: Some(self.turn),
        };
        self.message = format!("{}选择不出", self.player_name(player));
        self.recent_events.push(format!(
            "动作=不出；行动座位={}",
            self.scene_player_label(player)
        ));
        if player == 1 {
            self.character_comment = Some("这轮先让一下，我再找机会".to_string());
        }
        self.advance_turn();
        if self.consecutive_passes >= 2 {
            self.last_play.clear();
            self.last_combo = None;
            self.last_player = None;
            self.consecutive_passes = 0;
            // Actions belong to the finished round; the next round starts clean.
            self.player_actions = std::array::from_fn(|_| PlayerAction::default());
            self.message = format!("{}获得新一轮出牌权", self.player_name(self.current_player));
        }
    }

    fn advance_turn(&mut self) {
        self.current_player = (self.current_player + 1) % 3;
        self.turn += 1;
    }

    fn validate_bid(&self, score: u8) -> Result<(), String> {
        if score > 3 {
            return Err("叫分只能是 0 到 3 分".into());
        }
        if score > 0 && score <= self.highest_bid {
            return Err(format!("叫分必须高于当前的 {} 分", self.highest_bid));
        }
        Ok(())
    }

    fn apply_bid(&mut self, player: usize, score: u8) {
        self.bids[player] = Some(score);
        self.bid_turns += 1;
        if score > self.highest_bid {
            self.highest_bid = score;
            self.highest_bidder = Some(player);
            self.message = format!("{}叫 {} 分", self.player_name(player), score);
            self.recent_events.push(format!(
                "动作=叫地主；行动座位={}；叫分={score}",
                self.scene_player_label(player)
            ));
            if player == 1 {
                self.character_comment = Some(
                    if score == 3 {
                        "这副牌值得抢地主"
                    } else {
                        "牌力不错，我试着叫一手"
                    }
                    .to_string(),
                );
            }
        } else {
            self.message = format!("{}不叫", self.player_name(player));
            self.recent_events.push(format!(
                "动作=不叫；行动座位={}",
                self.scene_player_label(player)
            ));
            if player == 1 {
                self.character_comment = Some("这副牌不适合冒险，当农民更稳".to_string());
            }
        }
        if score == 3 || self.bid_turns >= 3 {
            self.finish_bidding();
        } else {
            self.advance_turn();
        }
    }

    fn finish_bidding(&mut self) {
        let landlord = self.highest_bidder.unwrap_or_else(|| {
            (0..3)
                .max_by_key(|player| bid_strength(&self.hands[*player]))
                .unwrap_or(USER)
        });
        if self.highest_bid == 0 {
            self.highest_bid = 1;
            self.bids[landlord] = Some(1);
        }
        self.landlord = Some(landlord);
        self.hands[landlord].extend(self.bottom_cards.iter().copied());
        sort_cards(&mut self.hands[landlord]);
        self.phase = GamePhase::Playing;
        self.current_player = landlord;
        self.message = format!(
            "{}以 {} 分成为地主",
            self.player_name(landlord),
            self.highest_bid
        );
        self.turn += 1;
    }

    fn run_ai_turns(&mut self) -> Result<(), String> {
        let mut steps = 0;
        while self.current_player != USER && self.winner.is_none() {
            if steps >= MAX_AI_STEPS {
                return Err("电脑行动步数超过安全限制，请重新开始本局".into());
            }
            steps += 1;
            let player = self.current_player;
            if self.phase == GamePhase::Bidding {
                let score = choose_ai_bid(&self.hands[player], self.highest_bid);
                self.apply_bid(player, score);
                continue;
            }
            if let Some(cards) = find_play(&self.hands[player], self.last_combo.as_ref()) {
                let combo = classify(&cards).expect("find_play must return a legal combo");
                self.apply_play(player, cards, combo);
            } else if self.can_pass(player) {
                self.apply_pass(player);
            } else if let Some(card) = self.hands[player].first().copied() {
                // Everyone else passed and the previous play cannot be beaten,
                // so this player leads the next round with the smallest card.
                self.apply_play(
                    player,
                    vec![card],
                    Combo {
                        kind: ComboKind::Single,
                        primary_rank: card.rank,
                        card_count: 1,
                    },
                );
            }
        }
        Ok(())
    }
}

struct PluginRandom(u64);

impl PluginRandom {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 { 0x5952_4348_4154 } else { seed })
    }

    fn next(&mut self) -> u64 {
        let mut value = self.0;
        value ^= value << 13;
        value ^= value >> 7;
        value ^= value << 17;
        self.0 = value;
        value
    }

    fn next_usize(&mut self, upper: usize) -> usize {
        (self.next() as usize) % upper
    }

    fn shuffle<T>(&mut self, values: &mut [T]) {
        for index in (1..values.len()).rev() {
            values.swap(index, self.next_usize(index + 1));
        }
    }
}

fn combo_description(combo: &Combo) -> String {
    let name = match combo.kind {
        ComboKind::Single => "单张",
        ComboKind::Pair => "对子",
        ComboKind::Triple => "三张",
        ComboKind::TripleSingle => "三带一",
        ComboKind::TriplePair => "三带一对",
        ComboKind::Straight => "顺子",
        ComboKind::PairStraight => "连对",
        ComboKind::Airplane => "飞机",
        ComboKind::AirplaneSingles => "飞机带单张",
        ComboKind::AirplanePairs => "飞机带对子",
        ComboKind::FourSingles => "四带二",
        ComboKind::FourPairs => "四带两对",
        ComboKind::Bomb => "炸弹",
        ComboKind::Rocket => "王炸",
    };
    format!("{name} {} 张", combo.card_count)
}

fn comment_for_combo(combo: &Combo, remaining: usize, opponent_danger: bool) -> &'static str {
    if opponent_danger {
        return "对手牌已经很少了，不能大意";
    }
    if remaining <= 2 {
        return "只剩最后几张了，这局有机会";
    }
    match combo.kind {
        ComboKind::Rocket => "王炸，局面稳了",
        ComboKind::Bomb => "炸弹压制，轮到我掌控节奏",
        ComboKind::Straight | ComboKind::PairStraight => "顺子推进，尽量减少手牌",
        ComboKind::Airplane | ComboKind::AirplaneSingles | ComboKind::AirplanePairs => {
            "飞机起飞，争取一波带走"
        }
        _ => "这手牌先试探一下",
    }
}

impl Default for LandlordGame {
    fn default() -> Self {
        Self::new()
    }
}

fn bid_strength(hand: &[Card]) -> u8 {
    let counts = rank_counts(hand);
    let high_cards = hand.iter().filter(|card| card.rank >= 15).count() as u8;
    let jokers = hand.iter().filter(|card| card.rank >= 16).count() as u8;
    let bombs = counts.values().filter(|count| **count == 4).count() as u8;
    let triples = counts.values().filter(|count| **count == 3).count() as u8;
    high_cards + jokers * 2 + bombs * 4 + triples
}

fn choose_ai_bid(hand: &[Card], highest_bid: u8) -> u8 {
    let strength = bid_strength(hand);
    let desired = match strength {
        0..=3 => 0,
        4..=6 => 1,
        7..=9 => 2,
        _ => 3,
    };
    if desired > highest_bid {
        desired
    } else {
        0
    }
}

fn build_deck() -> Vec<Card> {
    let mut cards = Vec::with_capacity(54);
    let mut id = 0;
    for rank in 3..=15 {
        for suit in 0..4 {
            cards.push(Card { id, rank, suit });
            id += 1;
        }
    }
    cards.push(Card {
        id,
        rank: 16,
        suit: 4,
    });
    cards.push(Card {
        id: id + 1,
        rank: 17,
        suit: 5,
    });
    cards
}

fn sort_cards(cards: &mut [Card]) {
    cards.sort_by_key(|card| (card.rank, card.suit));
}

/// Static per-rank labels indexed by card rank (3..=17).
const RANK_LABELS: [&str; 18] = [
    "", "", "", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K", "A", "2", "小王", "大王",
];

/// Static per-suit labels indexed by card suit (0..=5).
const SUIT_LABELS: [&str; 6] = ["♠", "♥", "♣", "♦", "J", "J"];

/// Static per-suit colors indexed by card suit (0..=5).
const SUIT_COLORS: [&str; 6] = ["black", "red", "black", "red", "black", "red"];

fn public_card(card: Card) -> PublicCard {
    PublicCard {
        id: card.id,
        rank: card.rank,
        rank_label: RANK_LABELS[card.rank as usize],
        suit: SUIT_LABELS[card.suit as usize],
        color: SUIT_COLORS[card.suit as usize],
    }
}

fn select_cards(hand: &[Card], ids: &[u8]) -> Result<Vec<Card>, String> {
    let requested: HashSet<u8> = ids.iter().copied().collect();
    if requested.len() != ids.len() {
        return Err("不能重复选择同一张牌".into());
    }
    let cards: Vec<Card> = hand
        .iter()
        .filter(|card| requested.contains(&card.id))
        .copied()
        .collect();
    if cards.len() != requested.len() {
        return Err("选择中包含不属于你的牌".into());
    }
    Ok(cards)
}

fn rank_counts(cards: &[Card]) -> BTreeMap<u8, usize> {
    let mut counts = BTreeMap::new();
    for card in cards {
        *counts.entry(card.rank).or_insert(0) += 1;
    }
    counts
}

fn consecutive(ranks: &[u8]) -> bool {
    ranks.windows(2).all(|pair| pair[1] == pair[0] + 1)
}

fn classify(cards: &[Card]) -> Option<Combo> {
    if cards.is_empty() {
        return None;
    }
    let counts = rank_counts(cards);
    let ranks: Vec<u8> = counts.keys().copied().collect();
    let count = cards.len();
    let make = |kind, primary_rank| {
        Some(Combo {
            kind,
            primary_rank,
            card_count: count,
        })
    };
    if count == 2 && ranks == [16, 17] {
        return make(ComboKind::Rocket, 17);
    }
    if counts.len() == 1 {
        let rank = ranks[0];
        return match count {
            1 => make(ComboKind::Single, rank),
            2 => make(ComboKind::Pair, rank),
            3 => make(ComboKind::Triple, rank),
            4 => make(ComboKind::Bomb, rank),
            _ => None,
        };
    }
    if count == 4 {
        return counts
            .iter()
            .find(|(_, value)| **value == 3)
            .and_then(|(rank, _)| make(ComboKind::TripleSingle, *rank));
    }
    if count == 5 {
        if let Some((rank, _)) = counts.iter().find(|(_, value)| **value == 3) {
            if counts.values().any(|value| *value == 2) {
                return make(ComboKind::TriplePair, *rank);
            }
        }
    }
    if count >= 5
        && counts.values().all(|value| *value == 1)
        && ranks.last().copied().unwrap_or(15) <= 14
        && consecutive(&ranks)
    {
        return make(ComboKind::Straight, *ranks.last()?);
    }
    if count >= 6
        && count.is_multiple_of(2)
        && counts.values().all(|value| *value == 2)
        && ranks.last().copied().unwrap_or(15) <= 14
        && consecutive(&ranks)
    {
        return make(ComboKind::PairStraight, *ranks.last()?);
    }
    let triple_ranks: Vec<u8> = counts
        .iter()
        .filter(|(rank, value)| **rank <= 14 && **value >= 3)
        .map(|(rank, _)| *rank)
        .collect();
    if triple_ranks.len() >= 2 && consecutive(&triple_ranks) {
        let groups = triple_ranks.len();
        if count == groups * 3 && counts.values().all(|value| *value == 3) {
            return make(ComboKind::Airplane, *triple_ranks.last()?);
        }
        let wing_counts: Vec<usize> = counts
            .iter()
            .filter(|(rank, _)| !triple_ranks.contains(rank))
            .map(|(_, value)| *value)
            .collect();
        if count == groups * 4 && wing_counts.iter().sum::<usize>() == groups {
            return make(ComboKind::AirplaneSingles, *triple_ranks.last()?);
        }
        if count == groups * 5
            && wing_counts.len() == groups
            && wing_counts.iter().all(|value| *value == 2)
        {
            return make(ComboKind::AirplanePairs, *triple_ranks.last()?);
        }
    }
    if count == 6 {
        if let Some((rank, _)) = counts.iter().find(|(_, value)| **value == 4) {
            return make(ComboKind::FourSingles, *rank);
        }
    }
    if count == 8 {
        if let Some((rank, _)) = counts.iter().find(|(_, value)| **value == 4) {
            let wings = counts
                .iter()
                .filter(|(other, _)| *other != rank)
                .map(|(_, value)| *value);
            if wings.clone().count() == 2 && wings.into_iter().all(|value| value == 2) {
                return make(ComboKind::FourPairs, *rank);
            }
        }
    }
    None
}

fn beats(candidate: &Combo, previous: &Combo) -> bool {
    if candidate.kind == ComboKind::Rocket {
        return previous.kind != ComboKind::Rocket;
    }
    if candidate.kind == ComboKind::Bomb && previous.kind != ComboKind::Bomb {
        return previous.kind != ComboKind::Rocket;
    }
    candidate.kind == previous.kind
        && candidate.card_count == previous.card_count
        && candidate.primary_rank > previous.primary_rank
}

fn find_play(hand: &[Card], previous: Option<&Combo>) -> Option<Vec<Card>> {
    let previous = match previous {
        None => return leading_play(hand),
        Some(combo) => combo,
    };
    if previous.kind == ComboKind::Rocket {
        return None;
    }
    let groups = group_by_rank(hand);
    if let Some(cards) = find_kind_play(&groups, previous) {
        return Some(cards);
    }
    if let Some(cards) = find_bomb(&groups, previous) {
        return Some(cards);
    }
    find_rocket(&groups)
}

/// Groups a hand by rank in ascending rank order.
fn group_by_rank(hand: &[Card]) -> Vec<(u8, Vec<Card>)> {
    let mut grouped: BTreeMap<u8, Vec<Card>> = BTreeMap::new();
    for card in hand {
        grouped.entry(card.rank).or_default().push(*card);
    }
    grouped.into_iter().collect()
}

/// Returns the smallest same-kind combo in `hand` that beats `previous`, if any.
fn find_kind_play(groups: &[(u8, Vec<Card>)], previous: &Combo) -> Option<Vec<Card>> {
    let primary = previous.primary_rank;
    let mut cards = Vec::new();
    match previous.kind {
        ComboKind::Single => {
            let (_, group) = groups.iter().find(|(rank, _)| *rank > primary)?;
            cards.push(group[0]);
        }
        ComboKind::Pair => {
            let (_, group) = groups
                .iter()
                .find(|(rank, group)| *rank > primary && group.len() >= 2)?;
            cards.extend_from_slice(&group[..2]);
        }
        ComboKind::Triple => {
            let (_, group) = groups
                .iter()
                .find(|(rank, group)| *rank > primary && group.len() >= 3)?;
            cards.extend_from_slice(&group[..3]);
        }
        ComboKind::TripleSingle => {
            let (triple_rank, triple) = groups
                .iter()
                .find(|(rank, group)| *rank > primary && group.len() >= 3)?;
            cards.extend_from_slice(&triple[..3]);
            let (_, kicker_group) = groups.iter().find(|(rank, _)| *rank != *triple_rank)?;
            cards.push(kicker_group[0]);
        }
        ComboKind::TriplePair => {
            let (triple_rank, triple) = groups
                .iter()
                .find(|(rank, group)| *rank > primary && group.len() >= 3)?;
            cards.extend_from_slice(&triple[..3]);
            let (_, pair) = groups
                .iter()
                .find(|(rank, group)| *rank != *triple_rank && group.len() >= 2)?;
            cards.extend_from_slice(&pair[..2]);
        }
        ComboKind::Straight => {
            let length = previous.card_count;
            let start = (3..=15 - length).find(|start| {
                let end = start + length - 1;
                end as u8 > primary
                    && (0..length).all(|offset| {
                        groups.iter().any(|(rank, group)| {
                            *rank as usize == start + offset && !group.is_empty()
                        })
                    })
            })?;
            for offset in 0..length {
                let (_, group) = groups
                    .iter()
                    .find(|(rank, _)| *rank as usize == start + offset)?;
                cards.push(group[0]);
            }
        }
        ComboKind::PairStraight => {
            let length = previous.card_count / 2;
            let start = (3..=15 - length).find(|start| {
                let end = start + length - 1;
                end as u8 > primary
                    && (0..length).all(|offset| {
                        groups.iter().any(|(rank, group)| {
                            *rank as usize == start + offset && group.len() >= 2
                        })
                    })
            })?;
            for offset in 0..length {
                let (_, group) = groups
                    .iter()
                    .find(|(rank, _)| *rank as usize == start + offset)?;
                cards.extend_from_slice(&group[..2]);
            }
        }
        ComboKind::Airplane => {
            let length = previous.card_count / 3;
            let start = (3..=15 - length).find(|start| {
                let end = start + length - 1;
                end as u8 > primary
                    && (0..length).all(|offset| {
                        groups.iter().any(|(rank, group)| {
                            *rank as usize == start + offset && group.len() >= 3
                        })
                    })
            })?;
            for offset in 0..length {
                let (_, group) = groups
                    .iter()
                    .find(|(rank, _)| *rank as usize == start + offset)?;
                cards.extend_from_slice(&group[..3]);
            }
        }
        ComboKind::AirplaneSingles => {
            let length = previous.card_count / 4;
            let start = (3..=15 - length).find(|start| {
                let end = start + length - 1;
                end as u8 > primary
                    && (0..length).all(|offset| {
                        groups.iter().any(|(rank, group)| {
                            *rank as usize == start + offset && group.len() >= 3
                        })
                    })
            })?;
            for offset in 0..length {
                let (_, group) = groups
                    .iter()
                    .find(|(rank, _)| *rank as usize == start + offset)?;
                cards.extend_from_slice(&group[..3]);
            }
            let end = start + length - 1;
            let wing_ranks: Vec<u8> = groups
                .iter()
                .filter(|(rank, _)| usize::from(*rank) < start || usize::from(*rank) > end)
                .take(length)
                .map(|(rank, _)| *rank)
                .collect();
            if wing_ranks.len() < length {
                return None;
            }
            for rank in wing_ranks {
                let (_, group) = groups.iter().find(|(candidate, _)| *candidate == rank)?;
                cards.push(group[0]);
            }
        }
        ComboKind::AirplanePairs => {
            let length = previous.card_count / 5;
            let start = (3..=15 - length).find(|start| {
                let end = start + length - 1;
                end as u8 > primary
                    && (0..length).all(|offset| {
                        groups.iter().any(|(rank, group)| {
                            *rank as usize == start + offset && group.len() >= 3
                        })
                    })
            })?;
            for offset in 0..length {
                let (_, group) = groups
                    .iter()
                    .find(|(rank, _)| *rank as usize == start + offset)?;
                cards.extend_from_slice(&group[..3]);
            }
            let end = start + length - 1;
            let pair_ranks: Vec<u8> = groups
                .iter()
                .filter(|(rank, group)| {
                    (usize::from(*rank) < start || usize::from(*rank) > end) && group.len() >= 2
                })
                .take(length)
                .map(|(rank, _)| *rank)
                .collect();
            if pair_ranks.len() < length {
                return None;
            }
            for rank in pair_ranks {
                let (_, group) = groups.iter().find(|(candidate, _)| *candidate == rank)?;
                cards.extend_from_slice(&group[..2]);
            }
        }
        ComboKind::FourSingles => {
            let (four_rank, four) = groups
                .iter()
                .find(|(rank, group)| *rank > primary && group.len() >= 4)?;
            cards.extend_from_slice(&four[..4]);
            let kickers: Vec<Card> = groups
                .iter()
                .filter(|(rank, _)| *rank != *four_rank)
                .flat_map(|(_, group)| group.iter().copied())
                .take(2)
                .collect();
            if kickers.len() < 2 {
                return None;
            }
            cards.extend(kickers);
        }
        ComboKind::FourPairs => {
            let (four_rank, four) = groups
                .iter()
                .find(|(rank, group)| *rank > primary && group.len() >= 4)?;
            cards.extend_from_slice(&four[..4]);
            let pair_ranks: Vec<u8> = groups
                .iter()
                .filter(|(rank, group)| *rank != *four_rank && group.len() >= 2)
                .take(2)
                .map(|(rank, _)| *rank)
                .collect();
            if pair_ranks.len() < 2 {
                return None;
            }
            for rank in pair_ranks {
                let (_, group) = groups.iter().find(|(candidate, _)| *candidate == rank)?;
                cards.extend_from_slice(&group[..2]);
            }
        }
        ComboKind::Bomb => {
            let (_, group) = groups
                .iter()
                .find(|(rank, group)| *rank > primary && group.len() >= 4)?;
            cards.extend_from_slice(&group[..4]);
        }
        ComboKind::Rocket => unreachable!("rocket handled by find_play"),
    }
    Some(cards)
}

/// Returns the smallest bomb in the hand. A bomb only beats a non-bomb combo;
/// when `previous` is a bomb, find_kind_play has already searched for a bigger one.
fn find_bomb(groups: &[(u8, Vec<Card>)], previous: &Combo) -> Option<Vec<Card>> {
    if previous.kind == ComboKind::Bomb {
        return None;
    }
    let (_, group) = groups.iter().find(|(_, group)| group.len() >= 4)?;
    Some(group[..4].to_vec())
}

/// Returns the rocket (both jokers) if the hand holds it.
fn find_rocket(groups: &[(u8, Vec<Card>)]) -> Option<Vec<Card>> {
    let (_, small_joker) = groups.iter().find(|(rank, _)| *rank == 16)?;
    let (_, big_joker) = groups.iter().find(|(rank, _)| *rank == 17)?;
    let mut cards = small_joker[..1].to_vec();
    cards.extend_from_slice(&big_joker[..1]);
    Some(cards)
}

fn leading_play(hand: &[Card]) -> Option<Vec<Card>> {
    let counts = rank_counts(hand);
    let unique: Vec<u8> = counts.keys().filter(|rank| **rank <= 14).copied().collect();
    let mut best_run: Vec<u8> = Vec::new();
    let mut current: Vec<u8> = Vec::new();
    for rank in unique {
        if current.last().map(|last| rank == *last + 1).unwrap_or(true) {
            current.push(rank);
        } else {
            if current.len() > best_run.len() {
                best_run = current.clone();
            }
            current = vec![rank];
        }
    }
    if current.len() > best_run.len() {
        best_run = current;
    }
    if best_run.len() >= 5 {
        return Some(
            best_run
                .into_iter()
                .filter_map(|rank| hand.iter().find(|card| card.rank == rank).copied())
                .collect(),
        );
    }
    if let Some((&rank, _)) = counts.iter().find(|(_, value)| **value == 3) {
        let mut cards: Vec<Card> = hand
            .iter()
            .filter(|card| card.rank == rank)
            .copied()
            .collect();
        if let Some(kicker) = hand
            .iter()
            .find(|card| card.rank != rank && counts[&card.rank] < 4)
            .copied()
        {
            cards.push(kicker);
        }
        return Some(cards);
    }
    if let Some((&rank, _)) = counts.iter().find(|(_, value)| **value == 2) {
        return Some(
            hand.iter()
                .filter(|card| card.rank == rank)
                .copied()
                .collect(),
        );
    }
    hand.first().copied().map(|card| vec![card])
}

#[cfg(test)]
mod tests {
    use super::{
        beats, classify, comment_for_combo, find_play, Card, Combo, ComboKind, GamePhase,
        LandlordGame, USER,
    };

    fn cards(ranks: &[u8]) -> Vec<Card> {
        ranks
            .iter()
            .enumerate()
            .map(|(id, rank)| Card {
                id: id as u8,
                rank: *rank,
                suit: 0,
            })
            .collect()
    }

    #[test]
    fn classifies_core_combinations() {
        assert_eq!(classify(&cards(&[3])).unwrap().kind, ComboKind::Single);
        assert_eq!(classify(&cards(&[4, 4])).unwrap().kind, ComboKind::Pair);
        assert_eq!(
            classify(&cards(&[5, 5, 5, 7])).unwrap().kind,
            ComboKind::TripleSingle
        );
        assert_eq!(
            classify(&cards(&[3, 4, 5, 6, 7])).unwrap().kind,
            ComboKind::Straight
        );
        assert_eq!(
            classify(&cards(&[3, 3, 4, 4, 5, 5])).unwrap().kind,
            ComboKind::PairStraight
        );
        assert_eq!(
            classify(&cards(&[3, 3, 3, 4, 4, 4])).unwrap().kind,
            ComboKind::Airplane
        );
        assert_eq!(
            classify(&cards(&[8, 8, 8, 8])).unwrap().kind,
            ComboKind::Bomb
        );
        assert_eq!(classify(&cards(&[16, 17])).unwrap().kind, ComboKind::Rocket);
    }

    #[test]
    fn hint_finds_combinations_beyond_the_old_candidate_cap() {
        // A high straight (10-J-Q-K-A) must beat a low straight even though the
        // old C(n,k) enumeration truncated after 128 candidates.
        let hand = cards(&[3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]);
        let low = Combo {
            kind: ComboKind::Straight,
            primary_rank: 7,
            card_count: 5,
        };
        let play = find_play(&hand, Some(&low)).expect("a higher straight must exist");
        let combo = classify(&play).expect("hint must be a legal combo");
        assert_eq!(combo.kind, ComboKind::Straight);
        assert!(beats(&combo, &low));
        assert_eq!(
            combo.primary_rank, 8,
            "the smallest covering straight is expected"
        );

        // A high-rank bomb must be found when it is the only way to beat a pair.
        let hand = cards(&[5, 5, 5, 5, 11, 12, 13, 14]);
        let pair = Combo {
            kind: ComboKind::Pair,
            primary_rank: 9,
            card_count: 2,
        };
        let play = find_play(&hand, Some(&pair)).expect("the bomb must be found");
        assert_eq!(classify(&play).unwrap().kind, ComboKind::Bomb);

        // The rocket must beat any non-rocket combo.
        let hand = cards(&[3, 4, 16, 17]);
        let triple = Combo {
            kind: ComboKind::Triple,
            primary_rank: 5,
            card_count: 3,
        };
        let play = find_play(&hand, Some(&triple)).expect("the rocket must be found");
        assert_eq!(classify(&play).unwrap().kind, ComboKind::Rocket);
    }

    #[test]
    fn compares_only_compatible_combinations() {
        let low_pair = classify(&cards(&[4, 4])).unwrap();
        let high_pair = classify(&cards(&[7, 7])).unwrap();
        let single = classify(&cards(&[10])).unwrap();
        let bomb = classify(&cards(&[3, 3, 3, 3])).unwrap();
        assert!(beats(&high_pair, &low_pair));
        assert!(!beats(&single, &low_pair));
        assert!(beats(&bomb, &high_pair));
    }

    #[test]
    fn rejects_sequences_containing_twos_or_jokers() {
        assert!(classify(&cards(&[11, 12, 13, 14, 15])).is_none());
        assert!(classify(&cards(&[13, 14, 15, 16, 17])).is_none());
    }

    #[test]
    fn classifies_airplane_wings_and_four_card_combinations() {
        assert_eq!(
            classify(&cards(&[3, 3, 3, 4, 4, 4, 7, 8])).unwrap().kind,
            ComboKind::AirplaneSingles
        );
        assert_eq!(
            classify(&cards(&[3, 3, 3, 4, 4, 4, 7, 7, 8, 8]))
                .unwrap()
                .kind,
            ComboKind::AirplanePairs
        );
        assert_eq!(
            classify(&cards(&[3, 3, 3, 4, 4, 4, 7, 7])).unwrap().kind,
            ComboKind::AirplaneSingles,
            "a pair may serve as two single wings"
        );
        assert_eq!(
            classify(&cards(&[3, 3, 3, 4, 4, 4, 5, 5])).unwrap().kind,
            ComboKind::AirplaneSingles
        );
        assert_eq!(
            classify(&cards(&[6, 6, 6, 6, 8, 9])).unwrap().kind,
            ComboKind::FourSingles
        );
        assert_eq!(
            classify(&cards(&[6, 6, 6, 6, 8, 8, 9, 9])).unwrap().kind,
            ComboKind::FourPairs
        );
    }

    #[test]
    fn fallback_comment_respects_opponent_danger() {
        let combo = classify(&cards(&[8, 8, 8, 8])).unwrap();
        assert_eq!(
            comment_for_combo(&combo, 4, true),
            "对手牌已经很少了，不能大意"
        );
    }

    #[test]
    fn terminal_scene_reports_character_team_outcome() {
        let mut game = LandlordGame::new_with_name_and_seed("测试角色".to_string(), 1);
        let winning_card = Card {
            id: 60,
            rank: 3,
            suit: 0,
        };
        game.landlord = Some(1);
        game.phase = GamePhase::Playing;
        game.current_player = 1;
        game.hands[1] = vec![winning_card];
        game.last_play.clear();
        game.last_combo = None;
        game.last_player = None;
        game.recent_events.clear();

        game.apply_play(1, vec![winning_card], classify(&[winning_card]).unwrap());

        let scene = game.scene_summary();
        assert!(scene.contains("座位1【角色本人：测试角色】获胜；角色阵营获胜"));
        assert!(scene.contains("牌局结束：座位1【角色本人：测试角色】获胜，角色阵营获胜"));
        assert_eq!(
            game.character_comment.as_deref(),
            Some("结束了，这局是我赢了")
        );
    }

    #[test]
    fn simulated_games_reach_a_winner_without_illegal_ai_moves() {
        for seed in 1..=5 {
            let mut game = LandlordGame::new_with_name_and_seed("YRChat".to_string(), seed);
            let mut user_turns = 0;
            while game.winner.is_none() && user_turns < 200 {
                assert_eq!(game.current_player, USER);
                user_turns += 1;
                if game.phase == GamePhase::Bidding {
                    let score = if game.highest_bid == 0 { 1 } else { 0 };
                    game.bid_user(score, Some(game.turn))
                        .expect("user bid must be legal");
                    continue;
                }
                match game.hint() {
                    Ok(ids) => game
                        .play_user_cards(&ids, Some(game.turn))
                        .expect("hinted play must be legal"),
                    Err(_) => game
                        .pass_user(Some(game.turn))
                        .expect("passing must be legal when no hint exists"),
                }
            }
            assert!(game.winner.is_some(), "simulated game did not finish");
        }
    }

    #[test]
    fn bidding_assigns_landlord_and_bottom_cards() {
        let mut game = (1..=100)
            .map(|seed| LandlordGame::new_with_name_and_seed("YRChat".to_string(), seed))
            .find(|candidate| candidate.phase == GamePhase::Bidding)
            .expect("a user bidding turn should be generated");
        assert_eq!(game.current_player, USER);
        game.bid_user(3, Some(game.turn))
            .expect("three points must finish bidding");
        assert_eq!(game.phase, GamePhase::Playing);
        let landlord = game.landlord.expect("bidding must assign a landlord");
        assert_eq!(landlord, USER);
        assert_eq!(game.hands[landlord].len(), 20);
        assert_eq!(game.bottom_cards.len(), 3);
    }

    #[test]
    fn rejects_stale_and_duplicate_bids_without_mutating_state() {
        let mut game = (1..=100)
            .map(|seed| LandlordGame::new_with_name_and_seed("YRChat".to_string(), seed))
            .find(|candidate| candidate.phase == GamePhase::Bidding)
            .expect("a user bidding turn should be generated");
        let turn = game.turn;
        assert!(game.bid_user(1, Some(turn + 1)).is_err());
        assert_eq!(game.turn, turn);
        assert_eq!(game.bids[USER], None);

        game.bid_user(3, Some(turn))
            .expect("the first bid should succeed");
        assert!(game.bid_user(3, Some(turn)).is_err());
    }

    #[test]
    fn new_games_never_wait_on_an_ai_turn() {
        for seed in 1..=1_000 {
            let game = LandlordGame::new_with_name_and_seed("YRChat".to_string(), seed);
            assert!(
                game.current_player == USER || game.winner.is_some(),
                "seed {seed} stopped on player {}",
                game.current_player
            );
        }
    }

    #[test]
    fn scene_summary_reports_character_identity_diagnostic() {
        for (landlord, expected) in [(1usize, "地主"), (0usize, "农民"), (2usize, "农民")] {
            let mut game = LandlordGame::new_with_name_and_seed("测试角色".to_string(), 1);
            game.landlord = Some(landlord);
            game.phase = GamePhase::Playing;
            game.hands[landlord].extend(game.bottom_cards.iter().copied());
            let scene = game.scene_summary();
            assert!(
                scene.contains(&format!("角色身份：{expected}")),
                "landlord={landlord} should report 角色身份：{expected}
{scene}"
            );
        }
    }

    #[test]
    fn scene_summary_keeps_character_play_cards_owned_by_seat_one() {
        let mut game = LandlordGame::new_with_name_and_seed("测试角色".to_string(), 7);
        let own_card = game.hands[1][0];
        game.hands[1] = vec![own_card];
        game.landlord = Some(1);
        game.phase = GamePhase::Playing;
        game.current_player = 1;
        game.last_play.clear();
        game.last_combo = None;
        game.last_player = None;
        game.recent_events.clear();

        game.apply_play(1, vec![own_card], super::classify(&[own_card]).unwrap());

        let scene = game.scene_summary();
        let card_label = format!(
            "{}{}",
            super::SUIT_LABELS[own_card.suit as usize],
            super::RANK_LABELS[own_card.rank as usize]
        );
        assert!(scene.contains("最后公开动作：座位1【角色本人：测试角色】"));
        assert!(scene.contains(&format!("公开牌面：{card_label}")));
        assert!(scene.contains("动作=出牌；出牌座位=座位1【角色本人：测试角色】"));
        assert!(!scene.contains("出牌座位=座位0【用户】"));
        assert_eq!(game.last_player, Some(1));
    }

    fn user_turn_game(hand: &[u8]) -> LandlordGame {
        let mut game = LandlordGame::new_with_name_and_seed("测试角色".to_string(), 1);
        game.landlord = Some(USER);
        game.phase = GamePhase::Playing;
        game.current_player = USER;
        game.hands[USER] = cards(hand);
        game.last_play.clear();
        game.last_combo = None;
        game.last_player = None;
        game.recent_events.clear();
        game
    }

    #[test]
    fn describe_selection_labels_a_pair_from_the_user_hand() {
        let game = user_turn_game(&[7, 7, 9]);
        let turn = game.turn;
        let hand_size = game.hands[USER].len();

        let preview = game.describe_selection(&[0, 1]);

        assert!(preview.valid);
        assert_eq!(preview.card_count, 2);
        assert_eq!(preview.label, "对子 2 张");
        assert!(preview.playable);
        assert_eq!(preview.reason, "");
        assert_eq!(game.turn, turn, "the preview must not advance the game");
        assert_eq!(game.hands[USER].len(), hand_size);
    }

    #[test]
    fn describe_selection_rejects_cards_of_different_ranks() {
        let game = user_turn_game(&[5, 9, 12]);

        let preview = game.describe_selection(&[0, 1, 2]);

        assert!(!preview.valid);
        assert_eq!(preview.card_count, 3);
        assert_eq!(preview.reason, "所选牌不是合法牌型");
        assert!(!preview.playable);
    }

    #[test]
    fn describe_selection_explains_a_combo_that_cannot_beat_the_previous_play() {
        let mut game = user_turn_game(&[4, 4, 9]);
        game.last_play = cards(&[11, 11]);
        game.last_combo = classify(&game.last_play);
        game.last_player = Some(2);

        let preview = game.describe_selection(&[0, 1]);

        assert!(preview.valid);
        assert_eq!(preview.label, "对子 2 张");
        assert!(!preview.playable);
        assert_eq!(preview.reason, "这手牌压不过上一手");
    }
}
