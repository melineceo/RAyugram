//! Standalone chat pages using the same static resources, pagination,
//! message grouping and anchor conventions as Export::Output::HtmlWriter.
mod media;
use super::{output::Stage, record::Record};
use anyhow::Result;
use chrono::{Local, TimeZone};
use html_escape::{encode_double_quoted_attribute as attr, encode_text as esc};
use serde_json::Value;
use std::{
    fs::File,
    io::{self, BufWriter, Write},
};
use unicode_segmentation::UnicodeSegmentation;

const PER_PAGE: usize = 1000;
fn resources(stage: &Stage) -> Result<()> {
    macro_rules! asset {
        ($name:expr) => {
            stage.create($name)?.write_all(include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/export_html/",
                $name
            )))?
        };
    }
    asset!("css/style.css");
    asset!("js/script.js");
    macro_rules! icons{
        ($($name:literal),+)=>{$(
            asset!(concat!("images/",$name,".png"));
            asset!(concat!("images/",$name,"@2x.png"));
        )+};
    }
    icons!(
        "back",
        "media_call",
        "media_contact",
        "media_file",
        "media_game",
        "media_location",
        "media_music",
        "media_photo",
        "media_shop",
        "media_video",
        "media_voice",
        "section_calls",
        "section_chats",
        "section_contacts",
        "section_frequent",
        "section_leftchats",
        "section_music",
        "section_other",
        "section_photos",
        "section_sessions",
        "section_stories",
        "section_web"
    );
    Ok(())
}

fn filename(page: usize) -> String {
    if page == 0 {
        "messages.html".into()
    } else {
        format!("messages{}.html", page + 1)
    }
}

fn open(stage: &Stage, title: &str, index: usize) -> Result<BufWriter<File>> {
    let mut out = BufWriter::new(stage.create(&filename(index))?);
    writeln!(
        out,
        r#"<!DOCTYPE html>
<html><head><meta charset="utf-8"><title>Exported Data</title>
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<link href="css/style.css" rel="stylesheet"><script src="js/script.js" type="text/javascript"></script>
</head><body onload="CheckLocation();"><div class="page_wrap">
<div class="page_header"><div class="content"><div class="text bold">{}</div></div></div>
<div class="page_body chat_page"><div class="history">"#,
        esc(title)
    )?;
    if index > 0 {
        writeln!(
            out,
            r#"<a class="pagination block_link" href="{}">Previous messages</a>"#,
            filename(index - 1)
        )?;
    }
    Ok(out)
}

fn close(out: &mut BufWriter<File>) -> io::Result<()> {
    writeln!(out, "</div></div></div></body></html>")?;
    out.flush()?;
    out.get_ref().sync_all()
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn number(v: &Value) -> i64 {
    v.as_i64().unwrap_or_default()
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn profile(name: &str, peer: u64, size: u8) -> String {
    let color = [0, 7, 4, 1, 6, 3, 5][(peer % 7) as usize] + 1;
    let mut words = name.split_whitespace();
    let first = |s: &str| s.graphemes(true).next().unwrap_or_default().to_uppercase();
    let mut initials = words.next().map(first).unwrap_or_default();
    if let Some(last) = words.next_back() {
        initials += &first(last);
    }
    format!(
        r#"<div class="userpic userpic{color}" style="width: {size}px; height: {size}px" title="{}"><div class="initials" style="line-height: {size}px">{}</div></div>"#,
        attr(name),
        esc(&initials)
    )
}

fn user_id(raw: &str) -> u64 {
    raw.trim_start_matches(|c: char| !c.is_ascii_digit())
        .parse()
        .unwrap_or(0)
}

fn link(url: &str, label: &str) -> String {
    // No active content in local exports from an untrusted sender.
    let url = url.trim();
    if url.is_empty() || url.contains(char::is_control) || url.contains('\\') {
        return label.to_owned();
    }
    let lower = url.to_ascii_lowercase();
    let scheme = if ["https://", "http://", "tg://", "mailto:", "tel:"]
        .iter()
        .any(|p| lower.starts_with(p))
    {
        ""
    } else if url.starts_with('/') || url.split('/').next().is_some_and(|p| p.contains(':')) {
        return label.to_owned();
    } else {
        "https://"
    };
    format!(
        r#"<a href="{scheme}{}" rel="noreferrer">{label}</a>"#,
        attr(url)
    )
}

fn rich(v: &Value) -> String {
    if let Some(parts) = v.as_array() {
        return parts.iter().map(rich).collect();
    }
    let raw = v.as_str().unwrap_or_else(|| s(&v["text"]));
    let text = esc(raw).replace('\n', "<br>");
    match s(&v["type"]) {
        "bold" => format!("<strong>{text}</strong>"),
        "italic" => format!("<em>{text}</em>"),
        "code" => format!("<code>{text}</code>"),
        "pre" => format!("<pre>{}</pre>", esc(raw)),
        "underline" => format!("<u>{text}</u>"),
        "strikethrough" => format!("<s>{text}</s>"),
        "blockquote" => format!("<blockquote>{text}</blockquote>"),
        "spoiler" => format!(
            r#"<span class="spoiler hidden" onclick="ShowSpoiler(this)"><span aria-hidden="true">{text}</span></span>"#
        ),
        "mention" => link(
            &format!("https://t.me/{}", raw.trim_start_matches('@')),
            &text,
        ),
        "text_link" => link(s(&v["href"]), &text),
        "link" => link(raw, &text),
        "email" => link(&format!("mailto:{raw}"), &text),
        "phone" => link(&format!("tel:{raw}"), &text),
        "hashtag" | "bot_command" | "cashtag" | "mention_name" | "custom_emoji" => {
            let (name, param) = match s(&v["type"]) {
                "hashtag" => ("ShowHashtag", "this.textContent.slice(1)"),
                "bot_command" => ("ShowBotCommand", "this.textContent.slice(1)"),
                "cashtag" => ("ShowCashtag", "this.textContent.slice(1)"),
                "mention_name" => ("ShowMentionName", ""),
                _ => ("ShowNotLoadedEmoji", ""),
            };
            format!(r#"<a href="" onclick="return {name}({param})">{text}</a>"#)
        }
        _ => text,
    }
}

fn reactions(out: &mut impl Write, v: &Value, account: u64) -> io::Result<()> {
    let list = array(&v["reactions"]);
    if list.is_empty() {
        return Ok(());
    }
    write!(out, r#"<span class="reactions">"#)?;
    for r in list {
        let peers = array(&r["recent"]);
        let active = if peers
            .iter()
            .any(|p| s(&p["from_id"]) == format!("user{account}"))
        {
            " active"
        } else {
            ""
        };
        let (paid, emoji) = match s(&r["type"]) {
            "paid" => (" paid", "⭐".into()),
            "custom_emoji" => (
                "",
                r#"<a href="" onclick="return ShowNotLoadedEmoji();">👋</a>"#.to_owned(),
            ),
            _ => ("", esc(s(&r["emoji"])).into_owned()),
        };
        write!(
            out,
            r#"<span class="reaction{active}{paid}"><span class="emoji">{emoji}</span>"#
        )?;
        if !peers.is_empty() {
            write!(out, r#"<span class="userpics">"#)?;
            for p in peers {
                write!(
                    out,
                    "{}",
                    profile(s(&p["from"]), user_id(s(&p["from_id"])), 20)
                )?;
            }
            write!(out, "</span>")?;
        }
        let count = number(&r["count"]);
        if peers.is_empty() || count > peers.len() as i64 {
            write!(out, r#"<span class="count">{count}</span>"#)?;
        }
        write!(out, "</span>")?;
    }
    write!(out, "</span>")
}

struct Previous {
    date: i32,
    sender: i64,
    bot: String,
    forwarder: String,
    forwarder_id: String,
}
impl Previous {
    fn new(r: &Record) -> Self {
        Self {
            date: r.date,
            sender: r.sender,
            bot: s(&r.value["via_bot"]).into(),
            forwarder: s(&r.value["forwarded_from"]).into(),
            forwarder_id: s(&r.value["forwarded_from_id"]).into(),
        }
    }
    fn can_join(&self, old: &Self) -> bool {
        let forwarded = !self.forwarder.is_empty() || !self.forwarder_id.is_empty();
        self.sender != 0
            && self.sender == old.sender
            && self.bot == old.bot
            && self.forwarder == old.forwarder
            && self.forwarder_id == old.forwarder_id
            && self.date.abs_diff(old.date) <= if forwarded { 1 } else { 900 }
    }
}

pub(super) struct Html {
    out: BufWriter<File>,
    title: String,
    account: u64,
    boundaries: Vec<i32>,
    last: i32,
    count: usize,
    separator: i64,
    day: Option<chrono::NaiveDate>,
    previous: Option<Previous>,
}

impl Html {
    pub fn new(stage: &Stage, title: &str, account: i64) -> Result<Self> {
        resources(stage)?;
        Ok(Self {
            out: open(stage, title, 0)?,
            title: title.to_owned(),
            account: account.unsigned_abs(),
            boundaries: Vec::new(),
            last: 0,
            count: 0,
            separator: 0,
            day: None,
            previous: None,
        })
    }
    fn reply(&self, id: i64) -> String {
        let page = self.boundaries.partition_point(|end| i64::from(*end) < id);
        let target = if page < self.boundaries.len() {
            format!("{}#go_to_message{id}", filename(page))
        } else {
            format!("#go_to_message{id}\" onclick=\"return GoToMessage({id})")
        };
        format!(r#"<a href="{target}">this message</a>"#)
    }
    pub fn push(&mut self, stage: &Stage, r: &Record) -> Result<()> {
        if self.count == PER_PAGE {
            self.boundaries.push(self.last);
            let index = self.boundaries.len();
            writeln!(
                self.out,
                r#"<a class="pagination block_link" href="{}">Next messages</a>"#,
                filename(index)
            )?;
            close(&mut self.out)?;
            self.out = open(stage, &self.title, index)?;
            self.count = 0;
            self.day = None;
        }
        self.last = r.id;
        self.count += 1;
        let time = Local
            .timestamp_opt(r.date.into(), 0)
            .single()
            .ok_or_else(|| anyhow::anyhow!("Недопустимая дата сообщения"))?;
        if self.day != Some(time.date_naive()) {
            self.previous = None;
            self.day = Some(time.date_naive());
            self.separator -= 1;
            writeln!(
                self.out,
                r#"<div class="message service" id="message{}"><div class="body details">{}</div></div>"#,
                self.separator,
                time.format("%-d %B %Y")
            )?;
        }
        let v = &r.value;
        let id = r.id;
        if let Some(text) = &r.service {
            self.previous = None;
            write!(
                self.out,
                r#"<div class="message service" id="message{id}"><div class="body details">{}</div>"#,
                esc(text)
            )?;
            media::render(&mut self.out, v)?;
            writeln!(self.out, "</div>")?;
            return Ok(());
        }
        let next = Previous::new(r);
        let joined = self
            .previous
            .as_ref()
            .is_some_and(|prev| next.can_join(prev));
        let class = if joined { " joined" } else { "" };
        writeln!(
            self.out,
            r#"<div class="message default clearfix{class}" id="message{id}">"#
        )?;
        let name = v["from"].as_str().unwrap_or("Deleted Account");
        if !joined {
            let bare = crate::ayu::filters::ayu_id(r.sender).unsigned_abs();
            writeln!(
                self.out,
                r#"<div class="pull_left userpic_wrap">{}</div>"#,
                profile(name, bare, 42)
            )?;
        }
        write!(
            self.out,
            r#"<div class="body"><div class="pull_right date details" title="{}">{}</div>"#,
            time.format("%d.%m.%Y %H:%M:%S UTC%:z"),
            time.format("%H:%M")
        )?;
        let via = if next.bot.is_empty() {
            String::new()
        } else {
            format!(" via {}", esc(&next.bot))
        };
        let forwarded = !next.forwarder.is_empty() || !next.forwarder_id.is_empty();
        if !joined {
            write!(
                self.out,
                r#"<div class="from_name">{}{}</div>"#,
                esc(name),
                if forwarded { "" } else { &via }
            )?;
        }
        if forwarded {
            if !joined {
                write!(
                    self.out,
                    r#"<div class="pull_left forwarded userpic_wrap">{}</div>"#,
                    profile(&next.forwarder, user_id(&next.forwarder_id), 42)
                )?;
            }
            write!(self.out, r#"<div class="forwarded body">"#)?;
            if !joined {
                write!(
                    self.out,
                    r#"<div class="from_name">{}{via}</div>"#,
                    esc(&next.forwarder)
                )?;
            }
        }
        if let Some(target) = v["reply_to_message_id"].as_i64() {
            let label = if v["reply_to_peer_id"].is_null() {
                self.reply(target)
            } else {
                "a message in another chat".into()
            };
            write!(
                self.out,
                r#"<div class="reply_to details">In reply to {label}</div>"#
            )?;
        }
        media::render(&mut self.out, v)?;
        let body = rich(&v["text"]);
        if !body.is_empty() {
            write!(self.out, r#"<div class="text">{body}</div>"#)?;
        }
        if let Some(author) = v["author"].as_str() {
            write!(
                self.out,
                r#"<div class="signature details">{}</div>"#,
                esc(author)
            )?;
        }
        if forwarded {
            write!(self.out, "</div>")?;
        }
        reactions(&mut self.out, v, self.account)?;
        writeln!(self.out, "</div></div>")?;
        self.previous = Some(next);
        Ok(())
    }
    pub fn finish(mut self) -> Result<()> {
        close(&mut self.out)?;
        Ok(())
    }
}
