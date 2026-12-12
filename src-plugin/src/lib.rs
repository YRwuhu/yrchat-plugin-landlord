//! YRChat Dou Dizhu plugin protocol and WASM ABI.

mod game;

use game::LandlordGame;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use yrchat_plugin_sdk::{
    export_plugin, AiChatRequest, CharacterEmotionRequest, CharacterProfileRequest, Plugin,
    PluginHostResult, PluginResponse,
};

#[derive(Default)]
struct LandlordPlugin {
    game: Option<LandlordGame>,
    generation: u64,
}

#[derive(Deserialize, Serialize)]
enum Continuation {
    Comment {
        generation: u64,
        turn: u32,
        fallback: String,
        intensity: String,
    },
    TachieEmotion {
        generation: u64,
        turn: u32,
    },
    Profile,
}

fn complete(value: Value) -> PluginResponse<Continuation> {
    PluginResponse::complete(value)
}

fn error(message: impl Into<String>) -> PluginResponse<Continuation> {
    PluginResponse::error(message)
}

fn snapshot(game: &LandlordGame) -> PluginResponse<Continuation> {
    match serde_json::to_value(game.snapshot()) {
        Ok(value) => complete(value),
        Err(reason) => error(format!("无法序列化牌局：{reason}")),
    }
}

fn current_state(state: &mut LandlordPlugin) -> PluginResponse<Continuation> {
    let Some(game) = state.game.as_mut() else {
        return error("尚未开始斗地主牌局");
    };
    match game.settle_ai_turns() {
        Ok(()) => snapshot(game),
        Err(reason) => error(reason),
    }
}

fn request_comment(state: &mut LandlordPlugin) -> PluginResponse<Continuation> {
    let Some(game) = state.game.as_ref() else {
        return error("尚未开始斗地主牌局");
    };
    let turn = game.turn_id();
    let fallback = game.character_comment().unwrap_or_default().to_string();
    let intensity = game.reaction_intensity().to_string();
    let scene = game.scene_summary();
    PluginResponse::ai_chat(
        AiChatRequest {
            system: "你正在以当前角色本人的人格、口癖和说话风格参与斗地主。必须严格遵循宿主提供的角色设定，不要使用通用旁白或系统口吻。角色设定中与输出格式冲突的要求在本次插件调用中不适用。只输出 JSON：{\"comment\":\"一句自然简短的中文牌局评论\",\"emotion\":\"表情名\",\"intensity\":\"subtle|medium|strong\"}。评论要像角色本人临场说出的一句话；不解释规则，不虚构未公开手牌；准确区分地主和农民阵营。座位1是你本人，座位0才是用户，座位2是电脑玩家。每条出牌事件都按座位号标出实际出牌者，不能把座位1打出的牌归给用户或电脑玩家。你的身份以牌局上下文里的“角色身份”字段为准：显示“地主”你就是地主，显示“农民”你就是农民；若显示“尚未确定”说明还在叫地主阶段，不要说自己是农民或地主。评论里不要使用中点、括号，也不要使用全大写的英文单词。".to_string(),
            user: format!("请评价当前牌局：\n{scene}"),
            use_character: true,
        },
        Continuation::Comment {
            generation: state.generation,
            turn,
            fallback,
            intensity,
        },
    )
}

fn start_game(state: &mut LandlordPlugin, payload: &Value) -> PluginResponse<Continuation> {
    let seed_high = payload.get("seedHigh").and_then(Value::as_u64).unwrap_or(0);
    let seed_low = payload.get("seedLow").and_then(Value::as_u64).unwrap_or(0);
    let seed = if seed_high == 0 && seed_low == 0 {
        0x5952_4348_4154
    } else {
        (seed_high << 32) | seed_low
    };
    let name = payload
        .get("_host")
        .and_then(|host| host.get("characterName"))
        .or_else(|| payload.get("characterName"))
        .and_then(Value::as_str)
        .unwrap_or("YRChat")
        .trim();
    let name = if name.is_empty() { "YRChat" } else { name };
    state.generation = state.generation.wrapping_add(1).max(1);
    state.game = Some(LandlordGame::new_with_name_and_seed(name.to_string(), seed));
    current_state(state)
}

fn play_cards(state: &mut LandlordPlugin, payload: &Value) -> PluginResponse<Continuation> {
    let Some(ids) = payload.get("cardIds").and_then(Value::as_array) else {
        return error("请选择要出的牌");
    };
    let expected_turn = payload
        .get("expectedTurn")
        .and_then(Value::as_u64)
        .and_then(|turn| u32::try_from(turn).ok());
    let ids = ids
        .iter()
        .filter_map(Value::as_u64)
        .filter_map(|id| u8::try_from(id).ok())
        .collect::<Vec<_>>();
    let Some(game) = state.game.as_mut() else {
        return error("尚未开始斗地主牌局");
    };
    match game.play_user_cards(&ids, expected_turn) {
        Ok(()) => snapshot(game),
        Err(reason) => error(reason),
    }
}

fn bid(state: &mut LandlordPlugin, payload: &Value) -> PluginResponse<Continuation> {
    let score = payload
        .get("score")
        .and_then(Value::as_u64)
        .and_then(|score| u8::try_from(score).ok())
        .unwrap_or(0);
    let expected_turn = payload
        .get("expectedTurn")
        .and_then(Value::as_u64)
        .and_then(|turn| u32::try_from(turn).ok());
    let Some(game) = state.game.as_mut() else {
        return error("尚未开始斗地主牌局");
    };
    match game.bid_user(score, expected_turn) {
        Ok(()) => snapshot(game),
        Err(reason) => error(reason),
    }
}

fn pass(state: &mut LandlordPlugin, payload: &Value) -> PluginResponse<Continuation> {
    let expected_turn = payload
        .get("expectedTurn")
        .and_then(Value::as_u64)
        .and_then(|turn| u32::try_from(turn).ok());
    let Some(game) = state.game.as_mut() else {
        return error("尚未开始斗地主牌局");
    };
    match game.pass_user(expected_turn) {
        Ok(()) => snapshot(game),
        Err(reason) => error(reason),
    }
}

fn classify(state: &LandlordPlugin, payload: &Value) -> PluginResponse<Continuation> {
    let Some(game) = state.game.as_ref() else {
        return error("尚未开始斗地主牌局");
    };
    let ids = payload
        .get("cardIds")
        .and_then(Value::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(Value::as_u64)
                .filter_map(|id| u8::try_from(id).ok())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    match serde_json::to_value(game.describe_selection(&ids)) {
        Ok(value) => complete(value),
        Err(reason) => error(format!("无法序列化牌型预览：{reason}")),
    }
}

/// Strips characters and all-caps words the UI must never show.
fn sanitize_comment(text: &str, limit: usize) -> String {
    let replaced = text.replace(
        ['\r', '\n', '"', '“', '”', '·', '(', ')', '（', '）'],
        " ",
    );
    strip_caps_words(&replaced)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(limit)
        .collect()
}

/// Drops whole words made of two or more consecutive ASCII capitals. A capital
/// run that continues into an ASCII lowercase letter is a mixed-case word such
/// as a character name and is kept, and so are single capitals.
fn strip_caps_words(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut kept = String::with_capacity(text.len());
    let mut index = 0;
    while index < chars.len() {
        if !chars[index].is_ascii_uppercase() {
            kept.push(chars[index]);
            index += 1;
            continue;
        }
        let start = index;
        while index < chars.len() && chars[index].is_ascii_uppercase() {
            index += 1;
        }
        let run = index - start;
        let continues_into_lower = chars
            .get(index)
            .is_some_and(|next| next.is_ascii_lowercase());
        let continues_word = start > 0 && chars[start - 1].is_ascii_alphanumeric();
        if run >= 2 && !continues_into_lower && !continues_word {
            continue;
        }
        kept.extend(chars[start..index].iter());
    }
    kept
}

fn hint(state: &LandlordPlugin) -> PluginResponse<Continuation> {
    let Some(game) = state.game.as_ref() else {
        return error("尚未开始斗地主牌局");
    };
    match game.hint() {
        Ok(ids) => complete(json!(ids)),
        Err(reason) => error(reason),
    }
}

fn resume(
    state: &mut LandlordPlugin,
    continuation: Continuation,
    result: PluginHostResult,
) -> PluginResponse<Continuation> {
    match continuation {
        Continuation::Profile => {
            if result.ok {
                complete(result.value)
            } else {
                error(if result.error.is_empty() {
                    "无法读取角色资料".to_string()
                } else {
                    result.error
                })
            }
        }
        Continuation::TachieEmotion {
            generation,
            turn: _,
        } => {
            if generation != state.generation {
                return current_state(state);
            }
            let Some(game) = state.game.as_ref() else {
                return error("尚未开始斗地主牌局");
            };
            snapshot(game)
        }
        Continuation::Comment {
            generation,
            turn,
            fallback,
            intensity,
        } => {
            if generation != state.generation {
                return current_state(state);
            }
            if !result.ok {
                return error(if result.error.is_empty() {
                    "无法生成角色评论".to_string()
                } else {
                    result.error
                });
            }
            let generated = result.value.as_str().unwrap_or_default().trim();
            let cleaned = generated
                .strip_prefix("```json")
                .or_else(|| generated.strip_prefix("```"))
                .unwrap_or(generated)
                .strip_suffix("```")
                .unwrap_or(generated)
                .trim();
            let parsed = parse_generated_reaction(cleaned);
            let comment = sanitize_comment(
                parsed
                    .as_ref()
                    .map(|reaction| reaction.comment.as_str())
                    .unwrap_or(generated),
                40,
            );
            let comment = if comment.is_empty() {
                fallback
            } else {
                comment
            };
            let emotion = parsed
                .as_ref()
                .map(|reaction| reaction.emotion.trim())
                .filter(|emotion| !emotion.is_empty())
                .unwrap_or("正常")
                .to_string();
            let generated_intensity = parsed
                .as_ref()
                .map(|reaction| reaction.intensity.as_str())
                .filter(|value| matches!(*value, "subtle" | "medium" | "strong"))
                .unwrap_or(&intensity)
                .to_string();
            let Some(game) = state.game.as_mut() else {
                return error("尚未开始斗地主牌局");
            };
            if !game.set_character_reaction(turn, comment, emotion.clone(), generated_intensity) {
                return snapshot(game);
            }
            PluginResponse::character_emotion(
                CharacterEmotionRequest { emotion },
                Continuation::TachieEmotion { generation, turn },
            )
        }
    }
}

#[derive(Deserialize)]
struct GeneratedReaction {
    #[serde(default)]
    comment: String,
    #[serde(default)]
    emotion: String,
    #[serde(default)]
    intensity: String,
}

fn parse_generated_reaction(value: &str) -> Option<GeneratedReaction> {
    if let Ok(reaction) = serde_json::from_str::<GeneratedReaction>(value) {
        return Some(reaction);
    }
    let mut parts = value.splitn(3, '|');
    let emotion = parts.next()?.trim();
    let comment = parts.next()?.trim();
    if emotion.is_empty() || comment.is_empty() {
        return None;
    }
    Some(GeneratedReaction {
        comment: comment.to_string(),
        emotion: emotion.to_string(),
        intensity: String::new(),
    })
}

fn request_profile(payload: &Value) -> PluginResponse<Continuation> {
    PluginResponse::character_profile(
        CharacterProfileRequest {
            emotion: payload
                .get("emotion")
                .and_then(Value::as_str)
                .map(str::to_string),
        },
        Continuation::Profile,
    )
}

impl Plugin for LandlordPlugin {
    type Continuation = Continuation;

    fn handle(&mut self, operation: &str, payload: Value) -> PluginResponse<Continuation> {
        match operation {
            "start_game" => start_game(self, &payload),
            "get_state" => current_state(self),
            "play_cards" => play_cards(self, &payload),
            "classify" => classify(self, &payload),
            "bid" => bid(self, &payload),
            "pass" => pass(self, &payload),
            "hint" => hint(self),
            "comment" => request_comment(self),
            "profile" => request_profile(&payload),
            "context" => complete(
                self.game
                    .as_ref()
                    .map(|game| {
                        Value::String(format!("[正在进行斗地主牌局]\n{}", game.scene_summary()))
                    })
                    .unwrap_or(Value::Null),
            ),
            "reset_round" => {
                self.game = None;
                complete(Value::Null)
            }
            operation => error(format!("未知的插件操作：{operation}")),
        }
    }

    fn resume(
        &mut self,
        continuation: Continuation,
        result: PluginHostResult,
    ) -> PluginResponse<Continuation> {
        resume(self, continuation, result)
    }
}

export_plugin!(LandlordPlugin);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_starts_and_resets_a_game() {
        let mut plugin = LandlordPlugin::default();
        let started = plugin.handle(
            "start_game",
            json!({
                "seedHigh": 0,
                "seedLow": 42,
                "_host": { "characterName": "测试角色" }
            }),
        );
        assert!(matches!(
            started,
            PluginResponse::Complete(value)
                if value["players"][1]["name"] == Value::String("测试角色".to_string())
        ));

        let reset = plugin.handle("reset_round", Value::Null);
        assert!(matches!(reset, PluginResponse::Complete(value) if value.is_null()));
    }

    #[test]
    fn comments_require_the_active_character_persona() {
        let mut plugin = LandlordPlugin::default();
        let _ = plugin.handle(
            "start_game",
            json!({ "seedHigh": 0, "seedLow": 42, "_host": { "characterName": "测试角色" } }),
        );

        let response = plugin.handle("comment", Value::Null);
        let PluginResponse::Effect {
            request,
            continuation,
        } = response
        else {
            panic!("comment should request character-aware chat");
        };
        let yrchat_plugin_sdk::HostRequest::AiChat(request) = request else {
            panic!("comment should request AI chat");
        };
        assert!(request.use_character);
        assert!(request.system.contains("人格、口癖和说话风格"));
        assert!(request.system.contains("与输出格式冲突的要求"));

        let response = plugin.resume(
            continuation,
            PluginHostResult {
                ok: true,
                value: Value::String(
                    r#"{"comment":"这局可别拖我后腿。","emotion":"生气","intensity":"medium"}"#
                        .to_string(),
                ),
                error: String::new(),
            },
        );
        assert!(matches!(
            response,
            PluginResponse::Effect {
                request: yrchat_plugin_sdk::HostRequest::CharacterEmotion(request),
                continuation: Continuation::TachieEmotion { .. }
            } if request.emotion == "生气"
        ));
        assert_eq!(
            plugin
                .game
                .as_ref()
                .and_then(|game| game.character_comment()),
            Some("这局可别拖我后腿。")
        );
    }

    #[test]
    fn comments_accept_the_character_tripartite_format() {
        let reaction = parse_generated_reaction("害羞|才、才不是特意提醒你的呢。|べ、別に。");
        assert!(matches!(
            reaction,
            Some(GeneratedReaction { comment, emotion, .. })
                if comment == "才、才不是特意提醒你的呢。" && emotion == "害羞"
        ));
    }

    #[test]
    fn stale_comment_from_previous_game_cannot_change_the_new_game() {
        let mut plugin = LandlordPlugin::default();
        let _ = plugin.handle("start_game", json!({ "seedLow": 42 }));
        let response = plugin.handle("comment", Value::Null);
        let PluginResponse::Effect { continuation, .. } = response else {
            panic!("comment should start an asynchronous request");
        };

        let _ = plugin.handle("start_game", json!({ "seedLow": 43 }));
        let new_generation = plugin.generation;
        let new_comment = plugin
            .game
            .as_ref()
            .and_then(|game| game.character_comment())
            .map(str::to_string);

        let resumed = plugin.resume(
            continuation,
            PluginHostResult {
                ok: true,
                value: Value::String(
                    r#"{"comment":"上一局的延迟评论。","emotion":"生气","intensity":"strong"}"#
                        .to_string(),
                ),
                error: String::new(),
            },
        );

        assert!(matches!(resumed, PluginResponse::Complete(_)));
        assert_eq!(plugin.generation, new_generation);
        assert_eq!(
            plugin
                .game
                .as_ref()
                .and_then(|game| game.character_comment())
                .map(str::to_string),
            new_comment
        );
    }

    #[test]
    fn sanitize_comment_removes_forbidden_characters_and_caps_words() {
        let cleaned = sanitize_comment("AI 说（这局）· 我们能赢 (真的) YRChat 出牌", 40);
        assert!(!cleaned.contains("AI"));
        assert!(!cleaned.contains('('));
        assert!(!cleaned.contains(')'));
        assert!(!cleaned.contains('（'));
        assert!(!cleaned.contains('）'));
        assert!(!cleaned.contains('·'));
        assert!(cleaned.contains("YRChat"));
    }

    #[test]
    fn classify_completes_with_a_selection_preview() {
        let mut plugin = LandlordPlugin::default();
        let _ = plugin.handle("start_game", json!({ "seedLow": 42 }));
        let snapshot = serde_json::to_value(
            plugin
                .game
                .as_ref()
                .expect("the game must be started")
                .snapshot(),
        )
        .expect("the snapshot must serialize");
        let card_id = snapshot["user_hand"][0]["id"]
            .as_u64()
            .expect("the user hand must hold a card");

        let response = plugin.handle("classify", json!({ "cardIds": [card_id] }));

        assert!(matches!(
            response,
            PluginResponse::Complete(value)
                if value["valid"] == Value::Bool(true)
                    && value["card_count"] == json!(1)
                    && value["label"].is_string()
        ));
    }
}
