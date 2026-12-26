//! Offers the functions of `logic::tools` to AI agents as `soulshop:tools`, which SoulMCP
//! reads. Without a reader nothing happens. They change the shop the way `/editshop` does.
//!
//! A function answers with fields, or with `refused` and `text` when nothing has changed. An
//! error means that the call itself was wrong.

mod change;
mod offers;
mod view;

use std::collections::BTreeMap;
use std::sync::Arc;

use soulshale_plugin::calls::{Answer, Call, Data};
use soulshale_plugin::{Concurrent, Ctx, Error, ErrorCode, Load, Result, data, scheduler};

use crate::SoulShop;
use crate::core::Core;
use crate::logic::tools::{self, Class, GUIDE, Input, Kind, TOOLS, Tool};

/// The version of the agreement followed.
const VERSION: (u32, u32) = (1, 2);

/// Why a function gives no answer.
enum No {
    /// Nothing has changed; a reason and a sentence for the agent.
    Refused(&'static str, String),
    /// The call was wrong.
    Broken(Error),
}

impl From<Error> for No {
    fn from(error: Error) -> Self {
        No::Broken(error)
    }
}

type Done = std::result::Result<Data, No>;

fn wrong(field: &str, why: &str) -> Error {
    Error::new(
        ErrorCode::InvalidArgument,
        format!("the field {field} {why}"),
    )
}

/// A request, read by what the function's description says of its fields.
struct Request<'a> {
    tool: &'static Tool,
    data: &'a Data,
}

impl Request<'_> {
    fn input(&self, name: &str) -> Result<Input> {
        let found = self.tool.input.iter().find(|input| input.name == name);
        found
            .copied()
            .ok_or_else(|| wrong(name, "is not described"))
    }

    /// A text that may be missing.
    fn optional(&self, name: &str) -> Result<Option<String>> {
        let text: Option<String> = self.data.get(name)?;
        match (self.input(name)?.kind, &text) {
            (Kind::Text(most), Some(text)) if text.chars().count() > most => {
                Err(wrong(name, "is too long"))
            }
            _ => Ok(text),
        }
    }

    fn text(&self, name: &str) -> Result<String> {
        self.optional(name)?
            .ok_or_else(|| wrong(name, "is missing"))
    }

    /// A price as `/editshop setprice` takes it, when it is given.
    fn price(&self, name: &str) -> std::result::Result<Option<f64>, No> {
        let Some(text) = self.optional(name)? else {
            return Ok(None);
        };
        tools::typed_price(&text).map(Some).ok_or_else(|| {
            let why = "A price is a number such as 12.50, or -1 for none.";
            No::Refused("invalid", why.to_owned())
        })
    }

    /// Which entries of a list of `total` are asked for, at most `most`.
    fn page(&self, total: usize, most: u32) -> Result<std::ops::Range<usize>> {
        let from = self.data.get("from")?;
        Ok(tools::page(total, from, self.data.get("limit")?, most))
    }
}

fn count(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// Who calls, for the log: the plugin the server vouches for, and the agent it names.
fn caller(call: &Call<'_>) -> String {
    let by = call.data().field("_by");
    let agent = by.and_then(|by| by.get::<String>("agent").ok());
    match agent {
        Some(agent) => format!("{} (agent {})", call.caller(), tools::spoken(&agent)),
        None => call.caller().to_owned(),
    }
}

/// The fields of the request, as `name=value` on one line.
fn given(data: &Data, tool: &Tool) -> String {
    let with: Vec<String> = tool
        .input
        .iter()
        .filter_map(|input| match data.field(input.name)? {
            Data::Text(value) => Some(format!("{}={}", input.name, tools::one_line(value))),
            Data::Int(value) => Some(format!("{}={value}", input.name)),
            Data::Float(value) => Some(format!("{}={value}", input.name)),
            _ => None,
        })
        .collect();
    with.join(" ")
}

/// `_by` can limit what a call may do: to say it beforehand only, or to one player, an area or a
/// number of blocks. No function here can keep to that, so none does anything then.
fn unheeded(request: &Data) -> Option<No> {
    let by = request.field("_by")?;
    let asks = |name| !matches!(by.field(name), None | Some(Data::Null));
    if !matches!(
        by.field("preview"),
        None | Some(Data::Null | Data::Bool(false))
    ) {
        return Some(No::Refused("no-preview", "There is no preview.".to_owned()));
    }
    ["player", "area", "blocks"].into_iter().any(asks).then(|| {
        let why = "This function cannot keep to _by.player, _by.area or _by.blocks.";
        No::Refused("not-heeded", why.to_owned())
    })
}

/// What goes back to the caller.
fn reply(done: Done) -> Result<Data> {
    match done {
        Ok(answer) => Ok(answer),
        Err(No::Refused(reason, text)) => Ok(data!({ "refused": reason, "text": text })),
        Err(No::Broken(error)) => Err(error),
    }
}

/// Answers a function that only reads.
fn read(core: &Core, tool: &'static Tool, call: &Call<'_>) -> Result<Data> {
    let request = Request {
        tool,
        data: call.data(),
    };
    reply(match unheeded(call.data()) {
        Some(no) => Err(no),
        None => view::run(core, &request),
    })
}

/// Answers a function that changes the shop: files are written in the background.
fn change_later(
    core: &Arc<Core>,
    tool: &'static Tool,
    call: &Call<'_>,
    answer: Answer,
) -> Result<()> {
    if let Some(no) = unheeded(call.data()) {
        return answer.send(reply(Err(no)));
    }
    let core = Arc::clone(core);
    let data = call.data().clone();
    let who = caller(call);
    scheduler::run_async(move || {
        let request = Request { tool, data: &data };
        let done = change::run(&core, &request).map(|changed| {
            // The change is made: nothing may turn its answer into an error now.
            let with = given(&data, tool);
            let gap = if with.is_empty() { "" } else { ": " };
            soulshale_plugin::info!("{who} used {}{gap}{with}{}", tool.name, changed.before);
            changed.answer
        });
        if let Err(e) = answer.send(reply(done)) {
            soulshale_plugin::warn!("the answer of {} did not reach {who}: {e}", tool.name);
        }
    })
    .map(drop)
}

/// The JSON Schema of one input.
fn schema(input: Input) -> Data {
    let text = input.text;
    match input.kind {
        Kind::Text(most) => data!({
            "type": "string", "maxLength": count(most), "description": text,
        }),
        Kind::Whole(least, most) => data!({
            "type": "integer", "minimum": least, "maximum": most, "description": text,
        }),
    }
}

/// A function as `describe` lists it.
fn listed(tool: &Tool) -> Data {
    let properties: BTreeMap<String, Data> = tool
        .input
        .iter()
        .map(|input| (input.name.to_owned(), schema(*input)))
        .collect();
    let required: Vec<&str> = tool
        .input
        .iter()
        .filter(|input| input.required)
        .map(|input| input.name)
        .collect();
    data!({
        "name": tool.name,
        "text": tool.text,
        "class": tool.class.word(),
        // Nothing here tells about players.
        "private": false,
        "foreign": tool.foreign,
        "input": data!({
            "type": "object",
            "properties": Data::Fields(properties),
            "required": required,
            "additionalProperties": false,
        }),
    })
}

fn describe() -> Data {
    let listed: Vec<Data> = TOOLS.iter().map(listed).collect();
    data!({ "guide": GUIDE, "tools": listed })
}

/// Offers the interface; the server withdraws it when the plugin stops or is reloaded.
pub fn register(load: &mut Load<SoulShop, Concurrent>) -> Result<()> {
    let mut offer = load.offer("soulshop:tools", VERSION);
    for tool in TOOLS {
        // None is open: a plugin in a sandbox needs the owner's approval for all of them.
        offer = if tool.class == Class::Read {
            offer.restricted(tool.name, move |this: &SoulShop, _: &Ctx<'_>, call| {
                read(&this.core, tool, call)
            })
        } else {
            offer.restricted_later(tool.name, move |this, _, call, answer| {
                change_later(&this.core, tool, call, answer)
            })
        };
    }
    offer
        .open("describe", |_: &SoulShop, _, _| Ok(describe()))
        .register()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::tools::Id;

    fn tool(id: Id) -> &'static Tool {
        TOOLS.iter().find(|tool| tool.id == id).unwrap()
    }

    #[test]
    fn requests_are_read_as_described() {
        let data = data!({ "section": "a".repeat(49), "buy": "1e3", "sell": "2", "from": 1 });
        let request = Request {
            tool: tool(Id::PriceSet),
            data: &data,
        };
        assert!(request.text("section").is_err());
        assert!(request.text("item").is_err());
        assert!(matches!(
            request.price("buy"),
            Err(No::Refused("invalid", _))
        ));
        assert!(matches!(request.price("sell"), Ok(Some(2.0))));
        assert_eq!(request.page(3, 50), Ok(1..3));
    }

    #[test]
    fn what_is_logged_stays_on_one_line() {
        let data = data!({ "section": "Blocks", "item": "a\n\nb", "buy": "5\n\n", "x": "y" });
        let line = given(&data, tool(Id::PriceSet));
        assert_eq!(line, "section=Blocks item=a  b buy=5  ");
    }

    #[test]
    fn what_no_function_can_keep_to_is_refused() {
        let refused = |by: Data| {
            let request = data!({ "section": "Blocks", "_by": by });
            match unheeded(&request) {
                Some(No::Refused(reason, _)) => Some(reason),
                _ => None,
            }
        };
        assert_eq!(refused(data!({ "agent": "a", "confirmed": true })), None);
        assert_eq!(refused(data!({ "preview": false })), None);
        assert_eq!(refused(data!({ "preview": true })), Some("no-preview"));
        assert_eq!(refused(data!({ "preview": "yes" })), Some("no-preview"));
        assert_eq!(refused(data!({ "player": "Ann" })), Some("not-heeded"));
        assert_eq!(refused(data!({ "area": data!({}) })), Some("not-heeded"));
        assert_eq!(refused(data!({ "blocks": 5 })), Some("not-heeded"));
    }

    #[test]
    fn the_description_lists_every_function_with_its_schema() {
        let described = describe();
        let listed: Vec<Data> = described.get("tools").unwrap();
        assert_eq!(listed.len(), TOOLS.len());
        let add = listed
            .iter()
            .find(|tool| tool.get::<String>("name").unwrap() == "item.add")
            .unwrap();
        assert_eq!(add.get::<String>("class").unwrap(), "danger");
        let input: Data = add.get("input").unwrap();
        let required: Vec<String> = input.get("required").unwrap();
        assert_eq!(required, ["section", "material", "buy", "sell"]);
        // The reader takes at most 64 kB.
        assert!(described.encode().unwrap().len() < 64 * 1024);
    }
}
