export interface LandlordCard {
  id: number;
  rank: number;
  rank_label: string;
  suit: string;
  color: string;
}

export interface LandlordPlayer {
  name: string;
  card_count: number;
  is_landlord: boolean;
  is_current: boolean;
  bid: number | null;
}

export interface LandlordPlayerAction {
  cards: LandlordCard[];
  passed: boolean;
  turn: number | null;
}

export interface SelectionPreview {
  valid: boolean;
  label: string;
  card_count: number;
  playable: boolean;
  reason: string;
}

export interface LandlordSnapshot {
  user_hand: LandlordCard[];
  players: LandlordPlayer[];
  bottom_cards: LandlordCard[];
  current_player: number;
  landlord: number | null;
  phase: 'bidding' | 'playing';
  bids: Array<number | null>;
  highest_bid: number;
  last_player: number | null;
  player_actions: LandlordPlayerAction[];
  can_pass: boolean;
  winner: number | null;
  message: string;
  turn: number;
  character_comment: string | null;
  character_emotion: string;
  reaction_intensity: 'subtle' | 'medium' | 'strong';
}
