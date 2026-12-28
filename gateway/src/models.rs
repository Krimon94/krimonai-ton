//! Our models: ids, prices and limits, read from a private file on the server.
//!
//! The file is not in the repository, because it maps our ids to the names the
//! model source uses. `models.example.json` shows the format with made-up values.
//!
//! The file is either a plain list of models, or `{"groups": [...], "models": [...]}`.
//! Groups are tasks such as "Code": each has a best
//! choice and maybe a cheaper one, and the alias `kai-<task>` that stands for the best.
//!
//! A model writes text (the default) or makes pictures (`"kind": "image"`). A picture model
//! has a price per picture by size instead of token prices and limits.

use std::collections::HashSet;

use serde::{Deserialize, Deserializer, de::Error as _};

/// Licences that let us resell access to a model.
/// A model under any other licence does not load. GLM-5.3 and Kimi-K3 were read 2026-12-20:
/// their terms for sellers of model access leave out relaying to models hosted by others.
/// The names of `reasoning_effort` levels, as the models' makers write them.
const EFFORTS: [&str; 7] = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];
const OPEN_LICENCES: [&str; 5] = ["Apache-2.0", "GLM-5.3", "Kimi-K3", "Llama", "MIT"];
/// One million tokens cost at most 1000 USD, and a context has at most 100 million
/// tokens. Both only catch typing errors and keep the arithmetic far from overflow.
const MAX_PRICE: u64 = 1_000_000_000;
const MAX_CONTEXT: u64 = 100_000_000;
/// The size of a picture when the request names none. Every picture model has it.
pub const PICTURE_SIZE: &str = "1024x1024";

/// What a model gives back.
#[derive(Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Text,
    /// Pictures from a text: `POST /v1/images/generations`.
    Image,
}

/// One line of the file. Unknown fields are an error, so a typing error is noticed.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    /// What people and programs see, such as `kai-something`.
    pub id: String,
    pub name: String,
    /// The same model at the source. Never leaves the gateway, not even into the log.
    pub source_id: String,
    pub licence: String,
    #[serde(default)]
    pub kind: Kind,
    /// Tokens of the prompt and the answer together. Not for picture models.
    #[serde(default)]
    pub context: u64,
    #[serde(default)]
    pub max_output: u64,
    /// Length of a usual answer. The estimate uses it.
    #[serde(default)]
    pub typical_output: u64,
    /// pUSD per token, which is the same number as micro-USD per million tokens.
    /// In the file: USD per million tokens, as a string such as "0.27".
    /// Not for picture models (0 when the file has none).
    #[serde(default, deserialize_with = "price")]
    pub input: u64,
    /// For the part of the prompt the source had in its cache. Without it: `input`.
    #[serde(default, deserialize_with = "some_price")]
    pub cached_input: Option<u64>,
    #[serde(default, deserialize_with = "price")]
    pub output: u64,
    /// Picture models only: pUSD per picture, by size such as "1024x1024".
    /// In the file: `{"1024x1024": "0.0102"}`, USD per picture.
    #[serde(default, deserialize_with = "pictures")]
    pub images: Vec<(String, u64)>,
    /// Picture models only: how the source writes a size, "x" (1024x1024) or "*" (1024*1024).
    /// Sizes everywhere else are always written with "x".
    #[serde(default)]
    pub size_joiner: Option<String>,
    /// Takes `reasoning_effort`.
    #[serde(default)]
    pub reasoning: bool,
    /// The levels of `reasoning_effort` this model takes, tried on the live API (2026-12-28).
    /// Empty on a reasoning model: any value is passed on, `low` is the default on the site.
    #[serde(default)]
    pub efforts: Vec<String>,
    /// The model's card in plain words: what for, strong side, what to know.
    #[serde(default)]
    pub description: Option<Words>,
    /// A closed model: its maker (`openai`, `anthropic`, see countries.rs). Only on the site,
    /// never through `/v1` or an alias, and only in the countries the maker allows
    /// (Denis, 2026-12-20 and 2026-12-22). Its licence is then the maker's, not an open one.
    #[serde(default)]
    pub closed: Option<String>,
}

/// The same words in each language of the site.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Words {
    pub en: String,
    pub ru: String,
    pub zh: String,
}

impl Words {
    /// English for any language we do not have.
    pub fn in_language(&self, language: &str) -> &str {
        match language {
            "ru" => &self.ru,
            "zh" => &self.zh,
            _ => &self.en,
        }
    }

    fn check(&self) -> Result<(), &'static str> {
        if [&self.en, &self.ru, &self.zh]
            .iter()
            .any(|w| w.trim().is_empty() || w.len() > 400)
        {
            Err("words in en, ru and zh, each 1 to 400 bytes")
        } else {
            Ok(())
        }
    }
}

/// A task, such as `code`, with the models that do it best.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    /// a-z only. The alias is `kai-` and the task.
    pub task: String,
    #[serde(default)]
    pub icon: String,
    pub title: Words,
    /// Our id of the best choice. The alias stands for it.
    pub best: String,
    #[serde(default)]
    pub cheaper: Option<String>,
    /// A closed model as the third row, on the site only. Never the alias.
    #[serde(default)]
    pub closed: Option<String>,
}

impl Group {
    pub fn alias(&self) -> String {
        format!("kai-{}", self.task)
    }

    pub fn has(&self, id: &str) -> bool {
        self.best == id || self.cheaper.as_deref() == Some(id) || self.closed.as_deref() == Some(id)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grouped {
    groups: Vec<Group>,
    models: Vec<Model>,
}

pub struct Models {
    list: Vec<Model>,
    groups: Vec<Group>,
}

impl Models {
    pub fn parse(json: &str) -> Result<Self, String> {
        let text = |e: serde_json::Error| e.to_string();
        let (list, groups) = if json.trim_start().starts_with('[') {
            (serde_json::from_str(json).map_err(text)?, Vec::new())
        } else {
            let Grouped { groups, models } = serde_json::from_str(json).map_err(text)?;
            (models, groups)
        };
        let mut ids = HashSet::new();
        for m in &list {
            m.check().map_err(|e| format!("{}: {e}", m.id))?;
            if !ids.insert(m.id.clone()) {
                return Err(format!("{}: the id is there twice", m.id));
            }
        }
        if list.is_empty() {
            return Err("no models".into());
        }
        let closed = |id: &String| list.iter().any(|m| &m.id == id && m.closed.is_some());
        let kind_of = |id: &String| {
            list.iter()
                .find(|m| &m.id == id)
                .map_or(Kind::Text, |m| m.kind)
        };
        for g in &groups {
            let alias = g.alias();
            let known = |id: &String| list.iter().any(|m| &m.id == id);
            let problem = if g.task.is_empty() || !g.task.bytes().all(|b| b.is_ascii_lowercase()) {
                Some("a task is a-z only")
            } else if !ids.insert(alias) {
                Some("the alias is there twice, or a model has its id")
            } else if !known(&g.best) || g.cheaper.as_ref().is_some_and(|c| !known(c)) {
                Some("best and cheaper must be ids of models in the list")
            } else if [Some(&g.best), g.cheaper.as_ref()]
                .into_iter()
                .flatten()
                .any(&closed)
            {
                Some("best and cheaper must be open models: the alias goes through the API")
            } else if g.closed.as_ref().is_some_and(|c| !closed(c)) {
                Some("closed must be the id of a closed model in the list")
            } else if [Some(&g.best), g.cheaper.as_ref(), g.closed.as_ref()]
                .into_iter()
                .flatten()
                .any(|id| {
                    list.iter()
                        .any(|m| &m.id == id && m.kind != kind_of(&g.best))
                })
            {
                Some("all models of a group must make the same kind of thing")
            } else if g.cheaper.as_ref() == Some(&g.best) {
                Some("cheaper must be another model")
            } else if g.icon.chars().count() > 4 {
                Some("an icon is at most 4 characters")
            } else {
                g.title.check().err()
            };
            if let Some(e) = problem {
                return Err(format!("group {}: {e}", g.task));
            }
        }
        Ok(Self { list, groups })
    }

    /// Our id or an alias: an alias gives the model it stands for now.
    pub fn get(&self, id: &str) -> Option<&Model> {
        let real = self
            .groups
            .iter()
            .find(|g| g.alias() == id)
            .map_or(id, |g| g.best.as_str());
        self.list.iter().find(|m| m.id == real)
    }

    /// In the order of the file.
    pub fn all(&self) -> &[Model] {
        &self.list
    }

    /// In the order of the file: the first is the default of a new chat.
    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    /// The first group the model stands in, best or cheaper.
    pub fn group_of(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.has(id))
    }

    #[cfg(test)]
    pub fn all_mut(&mut self) -> &mut [Model] {
        &mut self.list
    }
}

impl Model {
    fn check(&self) -> Result<(), &'static str> {
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "-.".contains(c);
        if !self
            .id
            .strip_prefix("kai-")
            .is_some_and(|rest| !rest.is_empty() && rest.chars().all(plain))
        {
            Err("an id is kai- and then a-z, 0-9, - or .")
        } else if self.name.trim().is_empty() || self.source_id.trim().is_empty() {
            Err("name and source_id must not be empty")
        } else if !self.efforts.is_empty()
            && (!self.reasoning || !self.efforts.iter().all(|e| EFFORTS.contains(&e.as_str())))
        {
            Err(
                "efforts: only a reasoning model has them, from none, minimal, low, medium, high, xhigh, max",
            )
        } else if self.kind == Kind::Image {
            self.picture()
        } else if !self.images.is_empty() {
            Err("images: prices per picture are for picture models (\"kind\": \"image\")")
        } else if let Some(maker) = &self.closed {
            if crate::countries::allowed(maker).is_none() {
                Err("closed: a maker we know (openai, anthropic, google)")
            } else {
                self.rest()
            }
        } else if !OPEN_LICENCES.contains(&self.licence.as_str()) {
            Err("the licence is not on the list of open licences")
        } else {
            self.rest()
        }
    }

    /// A picture model: open, a price for each size, and nothing of tokens.
    fn picture(&self) -> Result<(), &'static str> {
        if let Some(maker) = &self.closed {
            if crate::countries::allowed(maker).is_none() {
                return Err("closed: a maker we know (openai, anthropic, google)");
            }
        } else if !OPEN_LICENCES.contains(&self.licence.as_str()) {
            return Err("a picture model must be open, with a licence on the list");
        }
        if self.images.is_empty() {
            Err("images: a picture model needs a price for at least one size")
        } else if self.context + self.max_output + self.typical_output + self.input + self.output
            > 0
            || self.cached_input.is_some()
            || self.reasoning
        {
            Err("a picture model has no token prices, limits or reasoning")
        } else if let Some(words) = &self.description {
            words.check()
        } else {
            Ok(())
        }
    }

    /// Whether the model takes this level (a reasoning model without a list takes any).
    pub fn takes_effort(&self, effort: &str) -> bool {
        if self.efforts.is_empty() {
            EFFORTS.contains(&effort)
        } else {
            self.efforts.iter().any(|e| e == effort)
        }
    }

    /// Little thinking by default (Denis, 2026-12-20): `low`, else the lowest level above `none`.
    pub fn default_effort(&self) -> &str {
        if self.takes_effort("low") {
            "low"
        } else {
            self.efforts
                .iter()
                .map(String::as_str)
                .find(|e| *e != "none")
                .unwrap_or("low")
        }
    }

    /// The size when the request names none: the usual one, else the model's first.
    pub fn default_size(&self) -> &str {
        if self.picture_price(PICTURE_SIZE).is_some() {
            PICTURE_SIZE
        } else {
            self.images.first().map_or(PICTURE_SIZE, |(s, _)| s)
        }
    }

    /// A size as the source wants it written.
    pub fn source_size(&self, size: &str) -> String {
        match self.size_joiner.as_deref() {
            Some(j) if j != "x" => size.replacen('x', j, 1),
            _ => size.to_owned(),
        }
    }

    /// pUSD for one picture of this size, if the model makes it.
    pub fn picture_price(&self, size: &str) -> Option<u64> {
        self.images.iter().find(|(s, _)| s == size).map(|(_, p)| *p)
    }

    /// What every model must fit, open or closed.
    fn rest(&self) -> Result<(), &'static str> {
        if self.input == 0 || self.output == 0 {
            Err("a text model needs input and output prices")
        } else if self.context > MAX_CONTEXT || self.max_output >= self.context {
            Err("max_output must be below context, context at most 100 million")
        } else if self.typical_output == 0 || self.typical_output > self.max_output {
            Err("typical_output must be between 1 and max_output")
        } else if self.cached_input.is_some_and(|p| p > self.input) {
            Err("cached_input must not be above input")
        } else if let Some(words) = &self.description {
            words.check()
        } else {
            Ok(())
        }
    }
}

/// Exact: no floating point between the file and the bill.
fn parse_price(text: &str) -> Option<u64> {
    let (whole, part) = text.split_once('.').unwrap_or((text, "0"));
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(whole) || !digits(part) || part.len() > 6 {
        return None;
    }
    let p = whole
        .parse::<u64>()
        .ok()?
        .checked_mul(1_000_000)?
        .checked_add(format!("{part:0<6}").parse().ok()?)?;
    (1..=MAX_PRICE).contains(&p).then_some(p)
}

fn price<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    parse_price(&String::deserialize(d)?).ok_or_else(|| {
        D::Error::custom(
            "a price is USD per million tokens, as \"0.27\", above 0, up to 6 decimals",
        )
    })
}

fn some_price<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    price(d).map(Some)
}

/// `{"1024x1024": "0.0102"}`: USD per picture, kept as pUSD. Sizes are `<width>x<height>`.
fn pictures<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(String, u64)>, D::Error> {
    let map = std::collections::BTreeMap::<String, String>::deserialize(d)?;
    let size = |s: &str| {
        // A resolution such as "2k" (Nano Banana) or pixels such as "1536x1024".
        matches!(s, "1k" | "2k" | "4k" | "8k")
            || s.split_once('x').is_some_and(|(w, h)| {
                [w, h]
                    .iter()
                    .all(|n| !n.is_empty() && n.len() <= 5 && n.bytes().all(|b| b.is_ascii_digit()))
            })
    };
    map.into_iter()
        .map(|(s, p)| {
            // USD with up to 6 decimals, as a token price, then a million times more.
            match (size(&s), parse_price(&p)) {
                (true, Some(micro)) => Ok((s, micro * 1_000_000)),
                _ => Err(D::Error::custom(
                    "images: {\"1024x1024\": \"0.0102\"}, USD per picture above 0, up to 6 decimals",
                )),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn example() -> Value {
        serde_json::from_str(include_str!("../models.example.json")).unwrap()
    }

    #[test]
    fn the_example_loads() {
        let models = Models::parse(&example().to_string()).unwrap_or_else(|e| panic!("{e}"));
        let m = models.get("kai-example").unwrap();
        assert_eq!(
            (m.input, m.cached_input, m.output),
            (250_000, Some(50_000), 1_000_000)
        );
        assert!(
            models.get(&m.source_id).is_none(),
            "the source's name is not an id of ours"
        );
    }

    #[test]
    fn prices_are_exact() {
        for (text, p) in [
            ("0.27", 270_000),
            ("3", 3_000_000),
            ("0.000001", 1),
            ("1000", MAX_PRICE),
        ] {
            assert_eq!(parse_price(text), Some(p), "{text}");
        }
        for bad in [
            "",
            ".",
            "1.",
            ".5",
            "0",
            "0.0",
            "-1",
            "+1",
            "1e3",
            "0,27",
            "0.0000001",
            "1000.1",
            "99999999999999999999",
        ] {
            assert_eq!(parse_price(bad), None, "{bad}");
        }
    }

    #[test]
    fn broken_lists_are_refused() {
        for (field, value) in [
            ("licence", json!("proprietary")),
            ("id", json!("example")),
            ("id", json!("kai-")),
            ("id", json!("kai-Big model")),
            ("source_id", json!(" ")),
            ("max_output", json!(32_000)),
            ("typical_output", json!(0)),
            ("typical_output", json!(9_000)),
            ("cached_input", json!("0.26")),
            ("input", json!(0.25)),
            ("inptu", json!("0.25")),
        ] {
            let mut list = example();
            list["models"][0][field] = value.clone();
            assert!(
                Models::parse(&list.to_string()).is_err(),
                "{field}: {value}"
            );
        }
        let mut twice = example();
        twice["models"][1] = twice["models"][0].clone();
        assert!(Models::parse(&twice.to_string()).is_err());
        assert!(Models::parse("[]").is_err());
        assert!(Models::parse(r#"{"groups": [], "models": []}"#).is_err());
    }

    /// The real list is not in the repository; on a machine that has it, it must load.
    #[test]
    fn the_private_list_loads_where_it_is() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/models.json");
        if let Ok(text) = std::fs::read_to_string(path) {
            let models = Models::parse(&text).unwrap_or_else(|e| panic!("models.json: {e}"));
            for m in models.all() {
                assert!(m.description.is_some(), "{}: no card", m.id);
            }
        }
    }

    /// What the test server gets: made-up models in groups, with cards.
    #[test]
    fn the_testnet_list_loads() {
        let models = Models::parse(include_str!("../models.testnet.json"))
            .unwrap_or_else(|e| panic!("models.testnet.json: {e}"));
        assert_eq!(models.all().len(), 4);
        for m in models.all() {
            assert!(m.description.is_some(), "{}: no card", m.id);
        }
    }

    #[test]
    fn a_plain_list_still_loads() {
        let list = example()["models"].to_string();
        let models = Models::parse(&list).unwrap_or_else(|e| panic!("{e}"));
        assert!(models.groups().is_empty());
        assert!(models.get("kai-fast").is_none());
    }

    #[test]
    fn an_alias_gives_the_best_choice() {
        let models = Models::parse(&example().to_string()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(models.get("kai-code").unwrap().id, "kai-example-coder");
        assert_eq!(models.get("kai-fast").unwrap().id, "kai-example-small");
        assert!(models.get("kai-nothing").is_none());
        // The first group it stands in, as best or as cheaper.
        assert_eq!(models.group_of("kai-example-small").unwrap().task, "fast");
        assert_eq!(models.group_of("kai-example").unwrap().task, "smart");
        let m = models.get("kai-example").unwrap();
        assert!(
            m.description
                .as_ref()
                .unwrap()
                .in_language("zh")
                .contains("虚构")
        );
        assert_eq!(
            models.groups()[0].title.in_language("de"),
            "Quick answers",
            "English when we do not speak the language"
        );
    }

    #[test]
    fn picture_models_load_with_a_price_per_picture() {
        let models = Models::parse(&example().to_string()).unwrap_or_else(|e| panic!("{e}"));
        let m = models.get("kai-image").unwrap();
        assert_eq!(m.id, "kai-example-image");
        assert_eq!(m.kind, Kind::Image);
        // 0.01 USD in pUSD.
        assert_eq!(m.picture_price(PICTURE_SIZE), Some(10_000_000_000));
        assert_eq!(m.picture_price("512x512"), None);
        assert_eq!(models.get("kai-example").unwrap().kind, Kind::Text);
    }

    #[test]
    fn effort_levels_are_checked_and_the_default_is_little_thinking() {
        let with = |reasoning: bool, efforts: Value| {
            let mut list = example();
            list["models"][0]["reasoning"] = json!(reasoning);
            list["models"][0]["efforts"] = efforts;
            Models::parse(&list.to_string())
        };
        // Levels belong to a reasoning model and come from the known names.
        assert!(with(false, json!(["low"])).is_err());
        assert!(with(true, json!(["loud"])).is_err());
        let models = with(true, json!(["none", "high"])).expect("a list of levels");
        let m = models
            .get(&example()["models"][0]["id"].as_str().unwrap().to_string())
            .unwrap();
        assert!(m.takes_effort("high") && m.takes_effort("none"));
        assert!(!m.takes_effort("low") && !m.takes_effort("max"));
        // `low` is the default when it is taken, else the lowest above `none`.
        assert_eq!(m.default_effort(), "high");
        let models = with(true, json!(["none", "low", "high"])).unwrap();
        let id = example()["models"][0]["id"].as_str().unwrap().to_string();
        assert_eq!(models.get(&id).unwrap().default_effort(), "low");
        // Without a list: any known level, `low` by default.
        let models = with(true, json!([])).unwrap();
        let m = models.get(&id).unwrap();
        assert!(m.takes_effort("medium") && !m.takes_effort("banana"));
        assert_eq!(m.default_effort(), "low");
    }

    #[test]
    fn broken_picture_models_are_refused() {
        let at = |list: &Value| {
            list["models"]
                .as_array()
                .unwrap()
                .iter()
                .position(|m| m["kind"] == "image")
                .unwrap()
        };
        for (field, value) in [
            ("images", json!({})),
            ("images", json!({"1024x1024": "0"})),
            ("images", json!({"1024x1024": 0.01})),
            ("images", json!({"big": "0.01"})),
            ("input", json!("0.1")),
            ("context", json!(1000)),
            ("reasoning", json!(true)),
            ("closed", json!("nobody")),
            ("licence", json!("proprietary")),
            ("kind", json!("video")),
        ] {
            let mut list = example();
            let i = at(&list);
            list["models"][i][field] = value.clone();
            assert!(
                Models::parse(&list.to_string()).is_err(),
                "{field}: {value}"
            );
        }
        // A closed picture model of a known maker, priced by resolution, is fine; its default
        // size is its first when it has no 1024x1024.
        let mut list = example();
        let mut copy = list["models"][at(&list)].clone();
        copy["id"] = json!("kai-example-closed-image");
        copy["closed"] = json!("google");
        copy["licence"] = json!("maker's terms");
        copy["images"] = json!({"2k": "0.05", "4k": "0.1"});
        list["models"].as_array_mut().unwrap().push(copy);
        let models = Models::parse(&list.to_string()).expect("a closed picture model");
        assert_eq!(
            models
                .get("kai-example-closed-image")
                .unwrap()
                .default_size(),
            "2k"
        );
        // Prices per picture belong to picture models only.
        let mut list = example();
        list["models"][0]["images"] = json!({"1024x1024": "0.01"});
        assert!(Models::parse(&list.to_string()).is_err());
        // A text model without token prices does not load.
        let mut list = example();
        list["models"][0].as_object_mut().unwrap().remove("output");
        assert!(Models::parse(&list.to_string()).is_err());
        // A group gives one kind of thing: its alias goes to one address.
        let mut list = example();
        let image = list["groups"].as_array().unwrap().len() - 1;
        list["groups"][image]["cheaper"] = json!("kai-example-small");
        assert!(Models::parse(&list.to_string()).is_err());
    }

    #[test]
    fn broken_groups_are_refused() {
        for (field, value) in [
            ("task", json!("Fast")),
            ("task", json!("")),
            ("task", json!("example")),
            ("best", json!("kai-nothing")),
            ("cheaper", json!("kai-nothing")),
            ("cheaper", json!("kai-example-small")),
            ("icon", json!("⚡⚡⚡⚡⚡")),
            ("title", json!({"en": "Quick", "ru": "", "zh": "快"})),
            ("title", json!({"en": "Quick", "ru": "Быстро"})),
            ("titel", json!({"en": "a", "ru": "b", "zh": "c"})),
        ] {
            let mut list = example();
            list["groups"][0][field] = value.clone();
            assert!(
                Models::parse(&list.to_string()).is_err(),
                "{field}: {value}"
            );
        }
        let mut twice = example();
        twice["groups"][1] = twice["groups"][0].clone();
        assert!(Models::parse(&twice.to_string()).is_err());
        let mut words = example();
        words["models"][0]["description"] = json!({"en": "a", "ru": " ", "zh": "c"});
        assert!(Models::parse(&words.to_string()).is_err());
    }
}
