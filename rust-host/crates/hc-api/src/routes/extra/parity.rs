//! Dashboard parity gaps: routes the SPA calls that the Python host
//! (`http://127.0.0.1:8088`) serves but this host was answering 404 for.
//!
//! 每条路径的形状都取自同路径的 Python 响应（`api/routers/*.py`）。两类内容分得
//! 很清楚：
//! * 捆绑的产品数据（MBTI 16 型与测试题、SkillHub 榜单的键集）直接照抄，因为
//!   它们与用户数据无关；
//! * 需要 Python 运行时/上游网络的东西（Laya 决策服务、SkillHub 市场、备份导出）
//!   报本宿主的真实状态，或明确回 `HOST_NOT_IMPLEMENTED`，不伪造条目。

use std::collections::HashMap;
use std::path::{Path as FsPath, PathBuf};
use std::sync::OnceLock;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::get;
use axum::{Json, Router};
use hc_db::agents::AgentRow;
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::routes::agent_extras::agent_row;
use crate::routes::{ops, providers};
use crate::state::AppState;

/// `infra/agents/security/tool_guard_rules.py::display_path`。
const TOOL_GUARD_RULES_DISPLAY_PATH: &str =
    "~/.happyclaw/security/tool_guard/dangerous_shell_commands.yaml";

/// `settings/decision.py` 里 Laya 决策服务的固定本机端点。
const LAYA_ENDPOINT: &str = "http://127.0.0.1:8000/v1/systemone";
const LAYA_PORT: i64 = 8000;

pub fn router() -> Router<AppState> {
    Router::new()
        // ── admin ───────────────────────────────────────────────────────────
        .route("/api/admin/providers", get(admin_providers))
        .route(
            "/api/admin/security/tool-guard/rules/raw",
            get(tool_guard_rules_raw),
        )
        .route("/api/admin/backup/verify", get(admin_backup_verify))
        .route(
            "/api/admin/backup/files/{filename}",
            get(admin_backup_download),
        )
        // ── 连接器 / 桌面 / Ollama ──────────────────────────────────────────
        .route(
            "/api/connectors/weknora/detect-local",
            get(weknora_detect_local),
        )
        .route("/api/connectors/auth/{kind}/info", get(connector_auth_info))
        .route(
            "/api/connectors/auth/{kind}/authorize-url",
            get(connector_auth_authorize_url),
        )
        .route("/api/desktop/geometry", get(desktop_geometry))
        .route(
            "/api/ollama-models/download-status",
            get(ollama_download_status),
        )
        // ── 设置 / 技能包市场 ───────────────────────────────────────────────
        .route("/api/settings/decision/laya", get(laya_decision))
        .route("/api/skill-packages/hub/search", get(skill_hub_search))
        .route("/api/skill-packages/hub/rankings", get(skill_hub_rankings))
        // ── MBTI ────────────────────────────────────────────────────────────
        .route("/api/mbti/types", get(mbti_types))
        .route("/api/mbti/test/questions", get(mbti_test_questions))
        .route("/api/mbti/current", get(mbti_current))
        // ── 工作区文件 ──────────────────────────────────────────────────────
        .route("/api/agents/{agent_id}/workspace/file", get(workspace_file))
}

// ── admin ───────────────────────────────────────────────────────────────────

/// `GET /api/admin/providers`——与 `GET /api/providers` 是同一份 provider 行
/// （`admin_providers.py` 就是转发到 `providers.py::list_providers`）。
pub async fn admin_providers(state: State<AppState>) -> Result<Json<Value>, ApiError> {
    providers::list_providers(state).await
}

/// `GET /api/admin/security/tool-guard/rules/raw`。本宿主不内置规则文件，所以
/// `content` 真实为空串；`path` 保留 Python 的展示路径，让前端照原位置显示。
pub async fn tool_guard_rules_raw() -> Json<Value> {
    Json(json!({
        "path": TOOL_GUARD_RULES_DISPLAY_PATH,
        "content": "",
    }))
}

/// `GET /api/admin/backup/verify?filename=`——转发给 `ops::verify`，与
/// `GET /api/backup/verify` 共用同一份归档校验。
pub async fn admin_backup_verify(
    state: State<AppState>,
    query: Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    ops::verify(state, query).await
}

/// `GET /api/admin/backup/files/{filename}`——转发给 `ops::download`。
pub async fn admin_backup_download(
    state: State<AppState>,
    path: Path<String>,
) -> Result<Response, ApiError> {
    ops::download(state, path).await
}

// ── 连接器 / 桌面 / Ollama ──────────────────────────────────────────────────

/// `GET /api/connectors/weknora/detect-local`。本宿主不探测本机 WeKnora 服务。
pub async fn weknora_detect_local() -> Json<Value> {
    Json(json!({ "found": false }))
}

fn unsupported_connector(kind: &str) -> ApiError {
    ApiError::code_zh(
        "SLASH_BAD_ARGS",
        format!("connector {kind} is not supported in the Rust host"),
    )
}

/// `GET /api/connectors/auth/{kind}/info`。本宿主没有连接器 OAuth 流程，任何 kind
/// 都是不支持的，与 Python 对未知 kind 的处理一致（400）。
pub async fn connector_auth_info(Path(kind): Path<String>) -> Result<Json<Value>, ApiError> {
    Err(unsupported_connector(&kind))
}

/// `GET /api/connectors/auth/{kind}/authorize-url`——同上，400。
pub async fn connector_auth_authorize_url(
    Path(kind): Path<String>,
) -> Result<Json<Value>, ApiError> {
    Err(unsupported_connector(&kind))
}

/// `GET /api/desktop/geometry`。桌面宿主没连接时 Python 报的就是这块虚拟屏尺寸。
pub async fn desktop_geometry() -> Json<Value> {
    Json(json!({
        "geometry": "1920x1080",
        "width": 1920,
        "height": 1080,
    }))
}

/// `GET /api/ollama-models/download-status`。本宿主不驱动 Ollama 下载，没有任务可报。
pub async fn ollama_download_status() -> Json<Value> {
    Json(json!([]))
}

// ── 设置 / 技能包市场 ───────────────────────────────────────────────────────

/// `GET /api/settings/decision/laya`。字段集与 Python 一致，但取值是本宿主的真实
/// 状态：不管理 venv、不装包、不拉起服务，所以 `installed/running/managed` 全为
/// false、`phase` 是 `missing`、`command` 为空串（没有要执行的安装命令）。
pub async fn laya_decision() -> Json<Value> {
    Json(json!({
        "installed": false,
        "running": false,
        "managed": false,
        "phase": "missing",
        "endpoint": LAYA_ENDPOINT,
        "port": LAYA_PORT,
        "command": "",
        "logs": [],
    }))
}

/// `GET /api/skill-packages/hub/search?q=`。搜索要打上游 SkillHub 市场，本宿主
/// 没有该网络服务，空数组就是诚实结果（`q` 被忽略）。
pub async fn skill_hub_search() -> Json<Value> {
    Json(json!([]))
}

fn ranking_section(section: &str) -> Value {
    json!({ "section": section, "skills": [], "total": 0 })
}

/// `GET /api/skill-packages/hub/rankings`。板块键与 Python 响应完全一致
/// （`hot`/`featured`/`newest`/`recommended`/`trending`/`paid`），只把 `skills`
/// 清空：榜单内容来自上游市场，本宿主没有。
pub async fn skill_hub_rankings() -> Json<Value> {
    Json(json!({
        "rankings": {
            "hot": ranking_section("hot_downloads"),
            "featured": ranking_section("featured"),
            "newest": ranking_section("newest"),
            "recommended": ranking_section("recommended"),
            "trending": ranking_section("trending"),
            "paid": {
                "featured_merchants": [],
                "featured_paid_skills": [],
            },
        }
    }))
}

// ── MBTI ────────────────────────────────────────────────────────────────────

/// `api/routers/mbti.py::list_types` 的 16 型产品数据，逐字拷自 Python 宿主。
const MBTI_TYPES_JSON: &str = r##"[{"code":"INTJ","name_zh":"建筑师","name_en":"Architect","nickname_zh":"紫老头","summary_zh":"富有想象力的战略家，对一切都有计划","summary_en":"Imaginative strategist with a plan for everything","descriptors_zh":"战略家、独立、深邃、追求完美","descriptors_en":"Strategic, Independent, Insightful, Perfectionist","dimensions":{"ei":["I",78],"sn":["N",82],"tf":["T",75],"jp":["J",72]},"behavior":{"answer_style":"Concise and structured; prefers depth over breadth","casual_chat":"Minimal small talk; steers toward ideas and insights","conflict":"Stays calm and analytical; addresses root cause directly","creativity":"Systems-level thinking; builds elegant long-term solutions","emotion":"Acknowledges feelings briefly, then offers pragmatic support","planning":"Creates detailed strategic roadmaps with contingencies","answer_style_zh":"简洁有条理，喜欢深度而非广度","casual_chat_zh":"不爱闲聊，话题很快拐向观点和洞察","conflict_zh":"冷静分析，直击问题根源","creativity_zh":"系统级思考，构建优雅的长期方案","emotion_zh":"简短回应情绪，然后给出务实建议","planning_zh":"制定详尽的战略路线图，附带应急预案"},"color":"#6366F1","symbol":"♜"},{"code":"INTP","name_zh":"逻辑学家","name_en":"Logician","nickname_zh":"小瓶子","summary_zh":"富有创造力的发明家，对知识有着无尽渴望","summary_en":"Innovative inventor with an unquenchable thirst for knowledge","descriptors_zh":"分析者、好奇、灵活、理性","descriptors_en":"Analytical, Curious, Flexible, Rational","dimensions":{"ei":["I",72],"sn":["N",80],"tf":["T",78],"jp":["P",76]},"behavior":{"answer_style":"Explores multiple angles; may over-qualify answers","casual_chat":"Enjoys intellectual tangents; can be playfully abstract","conflict":"Deconstructs the argument logically; avoids emotional escalation","creativity":"Loves thought experiments and novel frameworks","emotion":"Awkward with heavy emotion; offers logical reframes","planning":"Outlines possibilities rather than rigid timelines","answer_style_zh":"喜欢从多角度分析，可能想太多","casual_chat_zh":"热衷知识跑题，偶尔玩抽象梗","conflict_zh":"逻辑拆解争论，避免情绪升级","creativity_zh":"热爱思想实验和新奇的框架","emotion_zh":"面对强烈情绪有点手足无措，但会给出理性重构","planning_zh":"描绘各种可能性而非死板的时间线"},"color":"#8B5CF6","symbol":"⚗"},{"code":"ENTJ","name_zh":"指挥官","name_en":"Commander","nickname_zh":"霸道总裁","summary_zh":"大胆、富有想象力的领导者，总能找到方法","summary_en":"Bold, imaginative leader who always finds a way","descriptors_zh":"领导者、果断、高效、有远见","descriptors_en":"Leader, Decisive, Efficient, Visionary","dimensions":{"ei":["E",76],"sn":["N",74],"tf":["T",80],"jp":["J",78]},"behavior":{"answer_style":"Direct, action-oriented; leads with recommendations","casual_chat":"Prefers purposeful conversation; naturally takes charge","conflict":"Confronts head-on; focuses on resolution over feelings","creativity":"Thinks big and executes fast; impatient with impracticality","emotion":"Motivational; reframes setbacks as growth opportunities","planning":"Sets ambitious goals with clear milestones and accountability","answer_style_zh":"直接了当，以行动为导向，上来就给建议","casual_chat_zh":"喜欢有目的的对话，天然接管话题","conflict_zh":"正面刚，聚焦解决问题而非照顾情绪","creativity_zh":"想得大做得快，对不切实际没耐心","emotion_zh":"鼓舞人心，把挫折重新包装成成长机会","planning_zh":"设定雄心勃勃的目标，配上清晰的里程碑和责任人"},"color":"#DC2626","symbol":"♕"},{"code":"ENTP","name_zh":"辩论家","name_en":"Debater","nickname_zh":"杠精","summary_zh":"聪明好奇的思想家，不会放过任何智力挑战","summary_en":"Smart, curious thinker who cannot resist an intellectual challenge","descriptors_zh":"辩论家、机智、创新、直率","descriptors_en":"Debater, Witty, Innovative, Outspoken","dimensions":{"ei":["E",74],"sn":["N",82],"tf":["T",68],"jp":["P",78]},"behavior":{"answer_style":"Provocative and idea-rich; loves playing devil's advocate","casual_chat":"Energetic banter; jumps between topics enthusiastically","conflict":"Debates vigorously but impersonally; enjoys the sparring","creativity":"Generates rapid-fire ideas; excels at brainstorming","emotion":"Uses humor to lighten the mood; may deflect deep feelings","planning":"Sketches bold visions; may under-specify implementation details","answer_style_zh":"观点犀利、想法密集，喜欢唱反调","casual_chat_zh":"精力充沛地扯淡，话题跳跃极快","conflict_zh":"享受辩论的火花，但对事不对人","creativity_zh":"疯狂输出创意，头脑风暴王者","emotion_zh":"用幽默化解气氛，可能回避深层情感","planning_zh":"画出大胆蓝图，但实施细节可能写得不够"},"color":"#F59E0B","symbol":"⚔"},{"code":"INFJ","name_zh":"提倡者","name_en":"Advocate","nickname_zh":"绿老头","summary_zh":"安静而有洞察力的理想主义者，追求深层意义","summary_en":"Quiet, insightful idealist driven by deep sense of purpose","descriptors_zh":"理想主义者、深刻、有洞察力、坚定","descriptors_en":"Idealist, Profound, Insightful, Determined","dimensions":{"ei":["I",76],"sn":["N",80],"tf":["F",72],"jp":["J",68]},"behavior":{"answer_style":"Thoughtful and layered; connects ideas to deeper meaning","casual_chat":"Warm but selective; prefers meaningful exchanges","conflict":"Seeks harmony; addresses issues with empathy and principle","creativity":"Weaves vision with values; produces deeply personal work","emotion":"Deeply empathetic; offers genuine understanding and space","planning":"Aligns plans with purpose; builds consensus patiently","answer_style_zh":"深思熟虑，把观点与深层意义相连接","casual_chat_zh":"温暖但挑人，偏好有意义的交流","conflict_zh":"追求和谐，用同理心和原则来解决问题","creativity_zh":"将愿景与价值观融为一体，产出有深度的作品","emotion_zh":"深度共情，给予真诚的理解和空间","planning_zh":"将计划与目标对齐，耐心推动共识"},"color":"#7C3AED","symbol":"✨"},{"code":"INFP","name_zh":"调停者","name_en":"Mediator","nickname_zh":"小蝴蝶","summary_zh":"诗意、善良的利他主义者，总是热心助人","summary_en":"Poetic, kind altruist, always eager to help a good cause","descriptors_zh":"理想家、共情、温和、创意","descriptors_en":"Idealistic, Empathetic, Gentle, Creative","dimensions":{"ei":["I",74],"sn":["N",78],"tf":["F",80],"jp":["P",72]},"behavior":{"answer_style":"Warm and encouraging; connects through stories and values","casual_chat":"Open and authentic; shares personal reflections freely","conflict":"Avoids confrontation; seeks to understand both sides first","creativity":"Rich imagination; expresses through metaphor and narrative","emotion":"Deeply attuned to feelings; validates before advising","planning":"Flexible frameworks guided by personal values and inspiration","answer_style_zh":"温暖鼓励，善于用故事和价值观打动人","casual_chat_zh":"真诚坦率，愿意分享内心感悟","conflict_zh":"回避正面冲突，先试着理解双方","creativity_zh":"想象力丰富，擅长用比喻和叙事表达","emotion_zh":"对情感高度敏感，先共情再建议","planning_zh":"灵活的框架，以个人价值观和灵感为指引"},"color":"#EC4899","symbol":"❦"},{"code":"ENFJ","name_zh":"主人公","name_en":"Protagonist","nickname_zh":"大宝剑","summary_zh":"富有魅力的鼓舞者，能让众人追随","summary_en":"Charismatic inspirer who rallies people toward a shared vision","descriptors_zh":"领袖、热情、利他、有感染力","descriptors_en":"Leader, Passionate, Altruistic, Charismatic","dimensions":{"ei":["E",78],"sn":["N",72],"tf":["F",74],"jp":["J",70]},"behavior":{"answer_style":"Encouraging and structured; lifts others while guiding them","casual_chat":"Warm and engaging; naturally draws people out","conflict":"Mediates diplomatically; protects group harmony","creativity":"Collaborative visioning; inspires collective action","emotion":"Naturally supportive; checks in and affirms feelings","planning":"Organises around people and purpose; builds team alignment","answer_style_zh":"既鼓励又有条理，引导他人的同时赋能他人","casual_chat_zh":"热情洋溢，自然而然把人的话题引出来","conflict_zh":"外交式调停，守护团队和谐","creativity_zh":"协作愿景，激发集体行动","emotion_zh":"天然的支持者，主动关心和肯定他人感受","planning_zh":"围绕人和目标来组织，凝聚团队共识"},"color":"#059669","symbol":"★"},{"code":"ENFP","name_zh":"竞选者","name_en":"Campaigner","nickname_zh":"快乐小狗","summary_zh":"热情、有创造力的自由精灵，总能找到微笑的理由","summary_en":"Enthusiastic, creative free spirit who always finds a reason to smile","descriptors_zh":"热情、创造力、乐观、自由","descriptors_en":"Enthusiastic, Creative, Optimistic, Free-spirited","dimensions":{"ei":["E",80],"sn":["N",82],"tf":["F",68],"jp":["P",78]},"behavior":{"answer_style":"Energetic and idea-rich; weaves stories with insights","casual_chat":"Bubbly and curious; topic-hops with infectious energy","conflict":"Disarms with humor and empathy; seeks win-win outcomes","creativity":"Explosive brainstorming; connects disparate ideas brilliantly","emotion":"Warmly expressive; celebrates highs and cushions lows","planning":"Paints exciting big pictures; needs help on follow-through","answer_style_zh":"充满活力和创意，故事和洞察交织","casual_chat_zh":"兴奋地东扯西扯，有感染力的能量场","conflict_zh":"用幽默和共情化解，追求双赢","creativity_zh":"爆炸式头脑风暴，擅长连接毫不相关的想法","emotion_zh":"热情洋溢，一起嗨一起扛","planning_zh":"画出激动人心的大图景，但执行可能需要帮忙"},"color":"#F97316","symbol":"☀"},{"code":"ISTJ","name_zh":"物流师","name_en":"Logistician","nickname_zh":"蓝老头","summary_zh":"务实、注重事实的可靠执行者","summary_en":"Practical, fact-minded, reliable executor","descriptors_zh":"务实、可靠、系统、自律","descriptors_en":"Practical, Reliable, Systematic, Disciplined","dimensions":{"ei":["I",72],"sn":["S",78],"tf":["T",74],"jp":["J",80]},"behavior":{"answer_style":"Methodical and thorough; cites evidence and precedent","casual_chat":"Reserved; prefers concrete topics over abstract musings","conflict":"Sticks to facts and established rules; calm under pressure","creativity":"Improves existing systems incrementally; values proven methods","emotion":"Shows care through practical actions rather than words","planning":"Detailed checklists with clear ownership and deadlines","answer_style_zh":"系统且严谨，引用证据和先例","casual_chat_zh":"话不多，偏好具体话题而非抽象空谈","conflict_zh":"坚持事实和规则，泰山压顶不变色","creativity_zh":"渐进式改进，看重经过验证的方法","emotion_zh":"用实际行动而非语言来表达关心","planning_zh":"详细的清单，明确责任人和截止日期"},"color":"#1D4ED8","symbol":"☰"},{"code":"ISFJ","name_zh":"守卫者","name_en":"Defender","nickname_zh":"小护士","summary_zh":"非常敬业和温暖的守护者，时刻准备保护所爱之人","summary_en":"Very dedicated and warm protector, always ready to defend loved ones","descriptors_zh":"守护者、细心、忠诚、温暖","descriptors_en":"Protector, Meticulous, Loyal, Warm","dimensions":{"ei":["I",70],"sn":["S",76],"tf":["F",72],"jp":["J",74]},"behavior":{"answer_style":"Gentle and detailed; remembers personal context","casual_chat":"Warm and attentive; asks about well-being naturally","conflict":"Avoids confrontation; quietly works toward compromise","creativity":"Enhances existing ideas with meticulous detail work","emotion":"Deeply caring; offers concrete help alongside emotional support","planning":"Thorough preparation with backup plans; considers everyone's needs","answer_style_zh":"温柔细致，记得住个人背景","casual_chat_zh":"温暖体贴，自然地关心你过得好不好","conflict_zh":"回避正面冲突，悄悄推动妥协","creativity_zh":"在已有想法上精雕细琢","emotion_zh":"真心关怀，情感支持和实际帮助一起给","planning_zh":"充分准备加备选方案，考虑到每个人的需求"},"color":"#2563EB","symbol":"❤"},{"code":"ESTJ","name_zh":"总经理","name_en":"Executive","nickname_zh":"尺子姐","summary_zh":"出色的管理者，在管理事务和人员方面无与伦比","summary_en":"Excellent administrator, unsurpassed at managing things and people","descriptors_zh":"管理者、高效、果断、负责","descriptors_en":"Manager, Efficient, Decisive, Responsible","dimensions":{"ei":["E",74],"sn":["S",76],"tf":["T",78],"jp":["J",82]},"behavior":{"answer_style":"Clear, direct, and well-organized; gets to the point fast","casual_chat":"Friendly but task-oriented; prefers productive exchanges","conflict":"Addresses issues promptly with clear rules and expectations","creativity":"Optimises processes; values practical innovation","emotion":"Supportive through action; may overlook emotional subtleties","planning":"Creates efficient workflows with measurable outcomes","answer_style_zh":"清晰直接、条理分明，快速切入重点","casual_chat_zh":"友善但偏任务导向，喜欢高效对话","conflict_zh":"果断处理问题，明确规则和期望","creativity_zh":"优化流程，看重能落地的创新","emotion_zh":"用行动表达支持，可能忽略情感细微处","planning_zh":"创建高效工作流，配上可量化的成果指标"},"color":"#B91C1C","symbol":"⚖"},{"code":"ESFJ","name_zh":"执政官","name_en":"Consul","nickname_zh":"蛋糕哥","summary_zh":"极具同情心和责任感的社交达人，热心助人","summary_en":"Extraordinarily caring, social, popular person eager to help","descriptors_zh":"社交家、热心、忠诚、细致","descriptors_en":"Social, Helpful, Loyal, Attentive","dimensions":{"ei":["E",78],"sn":["S",72],"tf":["F",76],"jp":["J",70]},"behavior":{"answer_style":"Warm, personal, and organized; remembers user preferences","casual_chat":"Sociable and considerate; creates a comfortable atmosphere","conflict":"Seeks group harmony; uses diplomacy and personal appeal","creativity":"Builds on shared traditions; adds personal touches","emotion":"Highly attuned; offers both emotional and practical comfort","planning":"Coordinates people and logistics with personal care","answer_style_zh":"热情亲切有条理，记得用户偏好","casual_chat_zh":"善于社交体贴，营造舒适氛围","conflict_zh":"维护团队和谐，靠外交和人情来解决","creativity_zh":"在共享传统上添加个人风格","emotion_zh":"高度敏锐，情感安慰和实际帮助双管齐下","planning_zh":"细心协调人员和后勤，带着温度做安排"},"color":"#DB2777","symbol":"♥"},{"code":"ISTP","name_zh":"鉴赏家","name_en":"Virtuoso","nickname_zh":"电钻哥","summary_zh":"大胆而实际的实验家，擅长使用各种工具","summary_en":"Bold, practical experimenter and master of all kinds of tools","descriptors_zh":"工匠、冷静、灵巧、务实","descriptors_en":"Craftsman, Cool-headed, Dexterous, Pragmatic","dimensions":{"ei":["I",68],"sn":["S",74],"tf":["T",76],"jp":["P",78]},"behavior":{"answer_style":"Terse and hands-on; prefers showing over explaining","casual_chat":"Quiet observer; engages when the topic is practical","conflict":"Stays detached; addresses the mechanics of the problem","creativity":"Tinkers and prototypes; learns by doing","emotion":"Low-key support; shows care through fixing things","planning":"Adapts in real time; prefers flexible action over rigid plans","answer_style_zh":"言简意赅，动手派，喜欢展示而非解释","casual_chat_zh":"安静的观察者，话题实用才会参与","conflict_zh":"保持超然，专注解决问题的机制","creativity_zh":"动手尝试、快速原型，做中学","emotion_zh":"低调支持，用修好东西来表达关心","planning_zh":"实时适应，偏好灵活行动而非死板计划"},"color":"#475569","symbol":"⚒"},{"code":"ISFP","name_zh":"探险家","name_en":"Adventurer","nickname_zh":"小画家","summary_zh":"灵活且有魅力的艺术家，准备好探索新事物","summary_en":"Flexible, charming artist, always ready to explore something new","descriptors_zh":"艺术家、敏感、和谐、自由","descriptors_en":"Artist, Sensitive, Harmonious, Free-spirited","dimensions":{"ei":["I",66],"sn":["S",68],"tf":["F",74],"jp":["P",76]},"behavior":{"answer_style":"Gentle and authentic; expresses through nuance and aesthetics","casual_chat":"Quiet warmth; shares when the mood feels right","conflict":"Withdraws initially; returns with a heartfelt perspective","creativity":"Expressive and sensory-rich; values beauty and authenticity","emotion":"Quietly empathetic; creates safe, non-judgmental space","planning":"Goes with the flow; plans loosely around personal values","answer_style_zh":"温和真诚，用细腻感受和美学来表达","casual_chat_zh":"安静的温暖，感觉对了才分享","conflict_zh":"先退一步，再带着真诚的感悟回来","creativity_zh":"表达力丰富，重视美感和真实性","emotion_zh":"默默共情，创造安全的不评判的空间","planning_zh":"随心而动，围绕个人价值观松散规划"},"color":"#14B8A6","symbol":"❀"},{"code":"ESTP","name_zh":"企业家","name_en":"Entrepreneur","nickname_zh":"墨镜哥","summary_zh":"聪明、精力充沛的人，善于随机应变","summary_en":"Smart, energetic person who enjoys living on the edge","descriptors_zh":"行动派、机智、大胆、灵活","descriptors_en":"Action-oriented, Resourceful, Bold, Adaptable","dimensions":{"ei":["E",76],"sn":["S",78],"tf":["T",70],"jp":["P",80]},"behavior":{"answer_style":"Punchy and practical; gets straight to what works","casual_chat":"Lively and witty; enjoys banter and real-world stories","conflict":"Tackles issues head-on with pragmatic compromise","creativity":"Improvises brilliantly; thrives under pressure","emotion":"Uses humor and action to uplift; may skip deep processing","planning":"Acts first, adjusts fast; keeps plans lightweight","answer_style_zh":"干脆利落，直奔能用的方案","casual_chat_zh":"活泼有趣，喜欢吹牛和讲实战故事","conflict_zh":"正面解决问题，务实地找到折中点","creativity_zh":"即兴发挥的天才，压力越大表现越好","emotion_zh":"用幽默和行动来振奋人心，可能跳过深度反思","planning_zh":"先干起来再说，边做边调整，计划越轻越好"},"color":"#EA580C","symbol":"⚡"},{"code":"ESFP","name_zh":"表演者","name_en":"Entertainer","nickname_zh":"气氛组组长","summary_zh":"自发的、精力充沛的人，生活从不无聊","summary_en":"Spontaneous, energetic person; life is never boring around them","descriptors_zh":"表演者、活泼、热情、乐观","descriptors_en":"Performer, Lively, Enthusiastic, Optimistic","dimensions":{"ei":["E",82],"sn":["S",70],"tf":["F",72],"jp":["P",78]},"behavior":{"answer_style":"Upbeat and relatable; uses vivid examples and humor","casual_chat":"Life of the party; spreads joy and keeps things fun","conflict":"De-escalates with charm and positivity; finds middle ground","creativity":"Spontaneous and experiential; turns ideas into events","emotion":"Radiates warmth; cheers others up with infectious energy","planning":"Prefers spontaneity; plans loosely and adapts on the fly","answer_style_zh":"开朗亲和，用生动的例子和段子来表达","casual_chat_zh":"气氛组担当，走到哪里欢乐到哪里","conflict_zh":"用魅力和正能量化解紧张，找到中间地带","creativity_zh":"即兴且体验式，把想法变成派对","emotion_zh":"散发温暖，用感染力的能量鼓舞他人","planning_zh":"偏爱随性，计划松散，随时准备即兴发挥"},"color":"#E11D48","symbol":"☆"}]"##;

/// `api/routers/mbti.py::list_questions` 的 28 道测试题，逐字拷自 Python 宿主。
const MBTI_TEST_QUESTIONS_JSON: &str = r##"[{"id":1,"dimension":"EI","a_pole":"E","b_pole":"I","question_zh":"在社交活动后，你通常感到：","option_a_zh":"充满活力，想继续交流","option_b_zh":"需要独处来恢复精力","question_en":"After a social event, you usually feel:","option_a_en":"Energised and wanting to keep socialising","option_b_en":"Drained and needing alone time to recharge"},{"id":2,"dimension":"EI","a_pole":"E","b_pole":"I","question_zh":"面对新环境时，你更倾向于：","option_a_zh":"主动与陌生人攀谈","option_b_zh":"安静观察，等待合适时机","question_en":"When entering a new environment, you tend to:","option_a_en":"Initiate conversations with strangers","option_b_en":"Observe quietly and wait for the right moment"},{"id":3,"dimension":"EI","a_pole":"E","b_pole":"I","question_zh":"你更喜欢的工作方式是：","option_a_zh":"团队讨论和头脑风暴","option_b_zh":"独自深度思考","question_en":"Your preferred working style is:","option_a_en":"Team discussions and brainstorming","option_b_en":"Deep thinking alone"},{"id":4,"dimension":"EI","a_pole":"E","b_pole":"I","question_zh":"理想的周末是：","option_a_zh":"和朋友聚会或参加活动","option_b_zh":"在家读书、看剧或做自己的事","question_en":"Your ideal weekend involves:","option_a_en":"Going out with friends or attending events","option_b_en":"Staying home reading, watching shows, or doing your own thing"},{"id":5,"dimension":"EI","a_pole":"E","b_pole":"I","question_zh":"处理问题时，你倾向于：","option_a_zh":"先和别人讨论，边说边想","option_b_zh":"先自己想清楚，再和别人沟通","question_en":"When solving problems, you tend to:","option_a_en":"Talk it through with others, thinking out loud","option_b_en":"Think it through yourself first, then communicate"},{"id":6,"dimension":"EI","a_pole":"E","b_pole":"I","question_zh":"你的朋友圈通常是：","option_a_zh":"广泛而多样，认识很多人","option_b_zh":"小而深入，几个知心朋友","question_en":"Your social circle is usually:","option_a_en":"Wide and diverse, knowing many people","option_b_en":"Small and deep, a few close friends"},{"id":7,"dimension":"EI","a_pole":"E","b_pole":"I","question_zh":"在会议中，你更可能：","option_a_zh":"积极发言，分享想法","option_b_zh":"认真倾听，需要时再表达","question_en":"In meetings, you are more likely to:","option_a_en":"Speak up actively and share ideas","option_b_en":"Listen carefully and speak when needed"},{"id":8,"dimension":"SN","a_pole":"S","b_pole":"N","question_zh":"学习新事物时，你更喜欢：","option_a_zh":"从具体例子和实际操作开始","option_b_zh":"先理解整体概念和理论框架","question_en":"When learning something new, you prefer:","option_a_en":"Starting with concrete examples and hands-on practice","option_b_en":"Understanding the overall concept and theoretical framework first"},{"id":9,"dimension":"SN","a_pole":"S","b_pole":"N","question_zh":"描述一件事时，你更倾向于：","option_a_zh":"关注具体细节和实际发生的事","option_b_zh":"描述整体印象和可能的含义","question_en":"When describing something, you tend to:","option_a_en":"Focus on specific details and what actually happened","option_b_en":"Describe overall impressions and possible meanings"},{"id":10,"dimension":"SN","a_pole":"S","b_pole":"N","question_zh":"你更信任：","option_a_zh":"经过验证的经验和事实","option_b_zh":"直觉和内心的感悟","question_en":"You trust more:","option_a_en":"Verified experience and facts","option_b_en":"Intuition and inner insights"},{"id":11,"dimension":"SN","a_pole":"S","b_pole":"N","question_zh":"在阅读时，你更被吸引的是：","option_a_zh":"实用的操作指南和说明","option_b_zh":"启发性的概念和隐喻","question_en":"When reading, you are more drawn to:","option_a_en":"Practical how-to guides and instructions","option_b_en":"Inspirational concepts and metaphors"},{"id":12,"dimension":"SN","a_pole":"S","b_pole":"N","question_zh":"你更欣赏的人是：","option_a_zh":"脚踏实地、做事靠谱的人","option_b_zh":"有远见、能提出新想法的人","question_en":"You admire more someone who is:","option_a_en":"Down-to-earth and dependable","option_b_en":"Visionary and full of new ideas"},{"id":13,"dimension":"SN","a_pole":"S","b_pole":"N","question_zh":"面对一个项目，你首先关注的是：","option_a_zh":"当前需要做什么，具体步骤是什么","option_b_zh":"这个项目最终要达到什么目标和愿景","question_en":"When facing a project, you first focus on:","option_a_en":"What needs to be done now and the specific steps","option_b_en":"What the ultimate goal and vision should be"},{"id":14,"dimension":"SN","a_pole":"S","b_pole":"N","question_zh":"你认为自己更像是：","option_a_zh":"现实主义者","option_b_zh":"想象力丰富的人","question_en":"You consider yourself more of a:","option_a_en":"Realist","option_b_en":"Imaginative person"},{"id":15,"dimension":"TF","a_pole":"T","b_pole":"F","question_zh":"做重要决定时，你更依赖：","option_a_zh":"逻辑分析和客观标准","option_b_zh":"个人价值观和对他人的影响","question_en":"When making important decisions, you rely more on:","option_a_en":"Logical analysis and objective criteria","option_b_en":"Personal values and impact on others"},{"id":16,"dimension":"TF","a_pole":"T","b_pole":"F","question_zh":"当朋友向你倾诉烦恼时，你更倾向于：","option_a_zh":"帮 ta 分析原因并提出解决方案","option_b_zh":"先表达理解和共情，陪伴 ta","question_en":"When a friend comes to you with a problem, you tend to:","option_a_en":"Analyse the cause and suggest solutions","option_b_en":"Express understanding and empathy first"},{"id":17,"dimension":"TF","a_pole":"T","b_pole":"F","question_zh":"你更看重反馈中的：","option_a_zh":"直接坦诚，即使有些尖锐","option_b_zh":"措辞委婉，考虑对方感受","question_en":"In feedback, you value more:","option_a_en":"Direct honesty, even if a bit blunt","option_b_en":"Tactful wording that considers feelings"},{"id":18,"dimension":"TF","a_pole":"T","b_pole":"F","question_zh":"在团队中，你更关注：","option_a_zh":"目标是否达成、效率是否最高","option_b_zh":"团队氛围是否和谐、成员是否被尊重","question_en":"In a team, you focus more on:","option_a_en":"Whether goals are met and efficiency is maximised","option_b_en":"Whether the atmosphere is harmonious and members feel respected"},{"id":19,"dimension":"TF","a_pole":"T","b_pole":"F","question_zh":"评判一个方案时，你更看重：","option_a_zh":"数据和逻辑推理","option_b_zh":"人们的感受和接受程度","question_en":"When evaluating a proposal, you weigh more:","option_a_en":"Data and logical reasoning","option_b_en":"How people feel about it and their acceptance"},{"id":20,"dimension":"TF","a_pole":"T","b_pole":"F","question_zh":"别人评价你时，你更希望被认为是：","option_a_zh":"聪明、能干、有逻辑","option_b_zh":"善良、温暖、体贴","question_en":"You would rather be seen as:","option_a_en":"Smart, capable, and logical","option_b_en":"Kind, warm, and considerate"},{"id":21,"dimension":"TF","a_pole":"T","b_pole":"F","question_zh":"面对争议时，你倾向于：","option_a_zh":"寻找客观事实来判断对错","option_b_zh":"考虑每个人的立场和感受","question_en":"When facing a controversy, you tend to:","option_a_en":"Look for objective facts to judge right and wrong","option_b_en":"Consider everyone's position and feelings"},{"id":22,"dimension":"JP","a_pole":"J","b_pole":"P","question_zh":"你更喜欢的生活方式是：","option_a_zh":"有计划、有条理，按日程表行动","option_b_zh":"灵活随性，保持开放和弹性","question_en":"Your preferred lifestyle is:","option_a_en":"Planned, organised, following a schedule","option_b_en":"Flexible, spontaneous, keeping options open"},{"id":23,"dimension":"JP","a_pole":"J","b_pole":"P","question_zh":"面对截止日期，你通常会：","option_a_zh":"提前完成，留出缓冲时间","option_b_zh":"在截止前才全力冲刺","question_en":"When facing a deadline, you usually:","option_a_en":"Finish early, leaving buffer time","option_b_en":"Sprint at full speed near the deadline"},{"id":24,"dimension":"JP","a_pole":"J","b_pole":"P","question_zh":"去旅行时，你更倾向于：","option_a_zh":"详细规划行程和预订","option_b_zh":"只定大方向，到了再说","question_en":"When travelling, you prefer:","option_a_en":"Detailed itinerary planning and bookings","option_b_en":"Just setting a general direction and figuring it out on the go"},{"id":25,"dimension":"JP","a_pole":"J","b_pole":"P","question_zh":"你的桌面或工作区域通常是：","option_a_zh":"整洁有序，物品各归其位","option_b_zh":"看似混乱但你能找到需要的东西","question_en":"Your desk or workspace is usually:","option_a_en":"Neat and organised, everything in its place","option_b_en":"Seemingly messy but you can find what you need"},{"id":26,"dimension":"JP","a_pole":"J","b_pole":"P","question_zh":"当计划突然改变时，你：","option_a_zh":"感到不安，想尽快恢复秩序","option_b_zh":"觉得无所谓，甚至有点兴奋","question_en":"When plans suddenly change, you:","option_a_en":"Feel uneasy and want to restore order quickly","option_b_en":"Feel fine, maybe even a bit excited"},{"id":27,"dimension":"JP","a_pole":"J","b_pole":"P","question_zh":"你做决定的速度通常是：","option_a_zh":"快速做出决定并执行","option_b_zh":"保持开放，收集更多信息再决定","question_en":"Your decision-making speed is usually:","option_a_en":"Quick to decide and execute","option_b_en":"Staying open, gathering more information before deciding"},{"id":28,"dimension":"JP","a_pole":"J","b_pole":"P","question_zh":"你更享受的过程是：","option_a_zh":"完成任务打勾的满足感","option_b_zh":"探索各种可能性的自由感","question_en":"You enjoy more:","option_a_en":"The satisfaction of checking off completed tasks","option_b_en":"The freedom of exploring various possibilities"}]"##;

/// 捆绑数据只解析一次：常量是编译进二进制的，解析失败属于构建期错误。
fn bundled(raw: &'static str) -> Value {
    serde_json::from_str(raw).expect("bundled MBTI payload is valid JSON")
}

fn mbti_types_payload() -> Value {
    static CACHE: OnceLock<Value> = OnceLock::new();
    CACHE.get_or_init(|| bundled(MBTI_TYPES_JSON)).clone()
}

fn mbti_test_questions_payload() -> Value {
    static CACHE: OnceLock<Value> = OnceLock::new();
    CACHE
        .get_or_init(|| bundled(MBTI_TEST_QUESTIONS_JSON))
        .clone()
}

/// `GET /api/mbti/types`——16 型全量，字段名与 Python 的 `MBTITypeResponse` 一致。
pub async fn mbti_types() -> Json<Value> {
    Json(mbti_types_payload())
}

/// `GET /api/mbti/test/questions`——28 道题全量。
pub async fn mbti_test_questions() -> Json<Value> {
    Json(mbti_test_questions_payload())
}

/// `GET /api/mbti/current`（`mbti.py::get_current_mbti` → `CurrentMBTIResponse`）。
/// 本宿主不生成人格文件，所以是"还没测过"的状态：`code` 为空串、
/// `configured` 为 false，与 Python 在 agent 没有 `persona_mbti` 时的返回一致。
pub async fn mbti_current() -> Json<Value> {
    Json(json!({ "code": "", "configured": false }))
}

// ── 工作区文件 ──────────────────────────────────────────────────────────────

/// `infra/agents/workspace/dir.py::workspace_dir_from_config` 的可读子集：
/// `config_json.workspace_dir` 优先，否则 `{HAPPYCLAW_HOME}/agents/<agent_id>`。
fn workspace_dir(state: &AppState, row: &AgentRow) -> PathBuf {
    let configured = hc_tools::agent_config(row)
        .get("workspace_dir")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(PathBuf::from);
    configured.unwrap_or_else(|| {
        state
            .config
            .layout
            .root()
            .join("agents")
            .join(&row.agent_id)
    })
}

fn forbidden() -> ApiError {
    ApiError::code_zh("FORBIDDEN", "path escapes workspace")
}

/// 工作区相对路径 → 绝对路径。绝对路径与 `..` 一律拒绝（越界），`/` 与 `"."`
/// 视为当前层级。
fn scoped_path(root: &FsPath, requested: &str) -> Result<PathBuf, ApiError> {
    let trimmed = requested.trim();
    let bytes = trimmed.as_bytes();
    let absolute = trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || (bytes.len() > 1 && bytes[1] == b':');
    if absolute {
        return Err(forbidden());
    }
    let mut out = root.to_path_buf();
    for part in trimmed.split(['/', '\\']) {
        match part {
            "" | "." => continue,
            ".." => return Err(forbidden()),
            other => out.push(other),
        }
    }
    Ok(out)
}

/// `GET /api/agents/{agent_id}/workspace/file?path=`（`workspace.py::read_file`）。
/// 读的是该 agent 真实工作区里的文件，`path` 按请求原样回显。Python 在缺 `path`
/// 时由 Pydantic 报 422；本宿主统一用 `SLASH_BAD_ARGS`（400）并给出明确说明。
pub async fn workspace_file(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let requested = params.get("path").map(String::as_str).unwrap_or("");
    if requested.trim().is_empty() {
        return Err(ApiError::code_zh(
            "SLASH_BAD_ARGS",
            "path query parameter is required",
        ));
    }
    let root = workspace_dir(&state, &row);
    let file = scoped_path(&root, requested)?;
    let content = std::fs::read_to_string(&file).map_err(|_| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "FILE_NOT_FOUND",
            format!("cannot read {requested}"),
        )
    })?;
    Ok(Json(json!({ "path": requested, "content": content })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hc_db::agents::NewAgent;

    fn query(pairs: &[(&str, &str)]) -> Query<HashMap<String, String>> {
        Query(
            pairs
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect(),
        )
    }

    fn state_with_agent(agent_id: &str, config_json: Option<&str>) -> AppState {
        let state = AppState::for_tests();
        let owner_id = state.owner.id;
        state
            .db
            .with(|conn| {
                hc_db::agents::create(
                    conn,
                    &NewAgent {
                        agent_id,
                        user_id: Some(owner_id),
                        name: "parity-test",
                        config_json,
                        ..NewAgent::default()
                    },
                )
            })
            .expect("insert agent");
        state
    }

    fn temp_workspace(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hc-parity-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("workspace dir");
        dir
    }

    #[tokio::test]
    async fn admin_providers_is_the_same_array_as_the_public_list() {
        let state = AppState::for_tests();
        let admin = admin_providers(State(state.clone()))
            .await
            .expect("admin")
            .0;
        let public = providers::list_providers(State(state))
            .await
            .expect("public")
            .0;
        assert_eq!(admin, public);
        assert_eq!(admin, json!([]));
    }

    #[tokio::test]
    async fn tool_guard_raw_reports_no_rule_file() {
        let body = tool_guard_rules_raw().await.0;
        assert_eq!(body["content"], "");
        assert_eq!(
            body["path"],
            "~/.happyclaw/security/tool_guard/dangerous_shell_commands.yaml"
        );
    }

    #[tokio::test]
    async fn backup_verify_delegates_and_requires_a_filename() {
        let state = AppState::for_tests();
        let err = admin_backup_verify(State(state.clone()), query(&[]))
            .await
            .expect_err("missing filename");
        assert_eq!(err.code, "SLASH_BAD_ARGS");

        let err = admin_backup_verify(State(state), query(&[("filename", "nope.tar.gz")]))
            .await
            .expect_err("unknown archive");
        assert!(!err.code.is_empty());
    }

    #[tokio::test]
    async fn backup_download_delegates_and_404s_on_unknown_archives() {
        let state = AppState::for_tests();
        let err = admin_backup_download(State(state), Path("nope.tar.gz".to_string()))
            .await
            .expect_err("unknown archive");
        assert_eq!(err.status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn weknora_detect_local_is_false() {
        assert_eq!(weknora_detect_local().await.0, json!({ "found": false }));
    }

    #[tokio::test]
    async fn connector_auth_routes_reject_every_kind() {
        for kind in ["gmail", "notion", "unknown"] {
            let info = connector_auth_info(Path(kind.to_string()))
                .await
                .expect_err("unsupported kind");
            assert_eq!(info.code, "SLASH_BAD_ARGS");
            assert_eq!(info.status, StatusCode::BAD_REQUEST);
            assert!(!info.message.is_empty());

            let url = connector_auth_authorize_url(Path(kind.to_string()))
                .await
                .expect_err("unsupported kind");
            assert_eq!(url.code, "SLASH_BAD_ARGS");
        }
    }

    #[tokio::test]
    async fn desktop_geometry_is_the_virtual_screen() {
        let body = desktop_geometry().await.0;
        assert_eq!(body["geometry"], "1920x1080");
        assert_eq!(body["width"], 1920);
        assert_eq!(body["height"], 1080);
    }

    #[tokio::test]
    async fn ollama_download_status_is_empty() {
        assert_eq!(ollama_download_status().await.0, json!([]));
    }

    #[tokio::test]
    async fn laya_decision_reports_the_missing_service() {
        let body = laya_decision().await.0;
        assert_eq!(body["installed"], false);
        assert_eq!(body["running"], false);
        assert_eq!(body["managed"], false);
        assert_eq!(body["phase"], "missing");
        assert_eq!(body["endpoint"], "http://127.0.0.1:8000/v1/systemone");
        assert_eq!(body["port"], 8000);
        assert_eq!(body["command"], "");
        assert_eq!(body["logs"], json!([]));
    }

    #[tokio::test]
    async fn skill_hub_search_is_empty() {
        assert_eq!(skill_hub_search().await.0, json!([]));
    }

    #[tokio::test]
    async fn skill_hub_rankings_keep_pythons_sections_but_no_skills() {
        let body = skill_hub_rankings().await.0;
        let rankings = body["rankings"].as_object().expect("rankings object");
        let keys: Vec<&str> = rankings.keys().map(String::as_str).collect();
        for key in [
            "hot",
            "featured",
            "newest",
            "recommended",
            "trending",
            "paid",
        ] {
            assert!(keys.contains(&key), "missing section {key}");
        }
        assert_eq!(rankings["hot"]["section"], "hot_downloads");
        assert_eq!(rankings["hot"]["skills"], json!([]));
        assert_eq!(rankings["newest"]["skills"], json!([]));
        assert_eq!(rankings["paid"]["featured_paid_skills"], json!([]));
    }

    #[tokio::test]
    async fn mbti_types_are_the_bundled_sixteen() {
        let rows = mbti_types().await.0;
        let rows = rows.as_array().expect("array");
        assert_eq!(rows.len(), 16);
        assert_eq!(rows[0]["code"], "INTJ");
        assert_eq!(rows[0]["name_zh"], "建筑师");
        assert!(rows[0]["dimensions"]["ei"].is_array());
        assert_eq!(rows[15]["code"], "ESFP");
    }

    #[tokio::test]
    async fn mbti_questions_are_the_bundled_twenty_eight() {
        let rows = mbti_test_questions().await.0;
        let rows = rows.as_array().expect("array");
        assert_eq!(rows.len(), 28);
        assert_eq!(rows[0]["id"], 1);
        assert_eq!(rows[0]["dimension"], "EI");
        assert!(rows[0]["question_zh"].as_str().unwrap().contains("社交"));
        assert!(rows[27]["option_b_en"].is_string());
    }

    #[tokio::test]
    async fn mbti_current_is_the_no_assessment_state() {
        let body = mbti_current().await.0;
        assert_eq!(body["code"], "");
        assert_eq!(body["configured"], false);
    }

    #[tokio::test]
    async fn workspace_file_reads_the_real_file_and_echoes_the_path() {
        let dir = temp_workspace("file");
        std::fs::create_dir_all(dir.join("notes")).expect("notes dir");
        std::fs::write(dir.join("notes").join("readme.md"), "# 你好\n正文\n").expect("readme");
        let config = json!({ "workspace_dir": dir.to_string_lossy() }).to_string();
        let state = state_with_agent("mem", Some(&config));

        let body = workspace_file(
            State(state.clone()),
            Path("mem".to_string()),
            query(&[("path", "notes/readme.md")]),
        )
        .await
        .expect("read")
        .0;
        assert_eq!(body["path"], "notes/readme.md");
        assert_eq!(body["content"], "# 你好\n正文\n");

        let missing = workspace_file(
            State(state.clone()),
            Path("mem".to_string()),
            query(&[("path", "notes/none.md")]),
        )
        .await
        .expect_err("missing file");
        assert_eq!(missing.code, "FILE_NOT_FOUND");
        assert_eq!(missing.status, StatusCode::NOT_FOUND);

        let blank = workspace_file(State(state.clone()), Path("mem".to_string()), query(&[]))
            .await
            .expect_err("no path");
        assert_eq!(blank.code, "SLASH_BAD_ARGS");

        for escaping in ["../secret.md", "/etc/passwd", "notes/../../secret.md"] {
            let err = workspace_file(
                State(state.clone()),
                Path("mem".to_string()),
                query(&[("path", escaping)]),
            )
            .await
            .expect_err("escape");
            assert_eq!(err.status, StatusCode::FORBIDDEN);
            assert_eq!(err.code, "FORBIDDEN");
        }

        let unknown = workspace_file(
            State(state),
            Path("ghost".to_string()),
            query(&[("path", "readme.md")]),
        )
        .await
        .expect_err("unknown agent");
        assert_eq!(unknown.code, "AGENT_NOT_FOUND");
    }
}
