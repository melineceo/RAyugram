use super::{array, attr, esc, number, rich, s};
use serde_json::Value;
use std::io::{self, Write};

fn relative(path: &str) -> Option<String> {
    let (folder, name) = path.split_once('/')?;
    if !super::super::Kind::ALL
        .iter()
        .any(|kind| kind.folder() == folder)
        || name.is_empty()
        || matches!(name, "." | "..")
        || name.contains(['/', ':', '\\'])
        || name.contains(char::is_control)
    {
        return None;
    }
    Some(
        attr(
            &path
                .replace('%', "%25")
                .replace('#', "%23")
                .replace('?', "%3F")
                .replace(' ', "%20"),
        )
        .into_owned(),
    )
}

fn votes(count: i64) -> String {
    match count {
        0 => "No votes".into(),
        1 => "1 vote".into(),
        _ => format!("{count} votes"),
    }
}
fn poll(out: &mut impl Write, p: &Value, task: bool) -> io::Result<()> {
    let title = rich(&p[if task { "title" } else { "question" }]);
    let kind = if task {
        "To-do List"
    } else if p["closed"] == true {
        "Final results"
    } else {
        "Anonymous poll"
    };
    write!(
        out,
        r#"<div class="media_wrap clearfix"><div class="media_poll"><div class="question bold">{title}</div><div class="details">{kind}</div>"#
    )?;
    for answer in array(&p["answers"]) {
        write!(out, r#"<div class="answer">- {}"#, rich(&answer["text"]))?;
        let count = number(&answer["voters"]);
        if count > 0 {
            write!(
                out,
                r#" <span class="details">{}{}</span>"#,
                votes(count),
                if answer["chosen"] == true {
                    ", chosen vote"
                } else {
                    ""
                }
            )?;
        }
        write!(out, "</div>")?;
    }
    if !task {
        write!(
            out,
            r#"<div class="total details">{}</div>"#,
            votes(number(&p["total_voters"]))
        )?;
    }
    write!(out, "</div></div>")
}

fn generic(
    out: &mut impl Write,
    class: &str,
    title: &str,
    text: &str,
    status: &str,
    href: Option<&str>,
) -> io::Result<()> {
    write!(out, r#"<div class="media_wrap clearfix">"#)?;
    if let Some(href) = href {
        write!(
            out,
            r#"<a class="media clearfix pull_left block_link {class}" href="{href}">"#
        )?;
    } else {
        write!(out, r#"<div class="media clearfix pull_left {class}">"#)?;
    }
    write!(
        out,
        r#"<div class="fill pull_left"></div><div class="body"><div class="title bold">{}</div>"#,
        esc(title)
    )?;
    if !text.is_empty() {
        write!(out, r#"<div class="description">{}</div>"#, esc(text))?;
    }
    if !status.is_empty() {
        write!(out, r#"<div class="status details">{}</div>"#, esc(status))?;
    }
    write!(
        out,
        "</div></{}></div>",
        if href.is_some() { "a" } else { "div" }
    )
}

fn duration(t: i64) -> String {
    if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, (t / 60) % 60, t % 60)
    } else {
        format!("{:02}:{:02}", t / 60, t % 60)
    }
}

fn file(out: &mut impl Write, v: &Value) -> io::Result<()> {
    let photo = v["photo"].is_string();
    let path = s(&v[if photo { "photo" } else { "file" }]);
    let kind = if photo { "photo" } else { s(&v["media_type"]) };
    let w = number(&v["width"]).max(0);
    let h = number(&v["height"]).max(0);
    let href = relative(path);
    let thumb = relative(s(&v["thumbnail"]));
    let image = match kind {
        "photo" => href.as_ref(),
        "sticker" if s(&v["mime_type"]) == "image/webp" => thumb.as_ref().or(href.as_ref()),
        "video_file" | "animation" | "sticker" => thumb.as_ref(),
        _ => None,
    };
    let run = duration(number(&v["duration_seconds"]));
    if let (Some(href), Some(image)) = (&href, image)
        && w > 0
        && h > 0
    {
        let class = match kind {
            "sticker" => "sticker",
            "video_file" => "video_file",
            "animation" => "animated",
            _ => "photo",
        };
        let max = if kind == "sticker" { 192. } else { 260. };
        let factor = (max / (w.max(h) as f64)).min(1.);
        let width = (w as f64 * factor).round().max(1.);
        let height = (h as f64 * factor).round().max(1.);
        write!(
            out,
            r#"<div class="media_wrap clearfix"><a class="{class}_wrap clearfix pull_left" href="{href}">"#
        )?;
        if kind == "video_file" {
            write!(
                out,
                r#"<div class="video_play_bg"><div class="video_play"></div></div><div class="video_duration">{run}</div>"#
            )?;
        }
        write!(
            out,
            r#"<img class="{class}" style="width: {width}px; height: {height}px" src="{image}" loading="lazy" alt=""></a></div>"#
        )?;
        return Ok(());
    }
    let (class, title) = match kind {
        "photo" => ("media_photo", "Photo"),
        "sticker" => ("media_photo", "Sticker"),
        "video_file" => ("media_video", "Video file"),
        "video_message" => ("media_video", "Video message"),
        "animation" => ("media_video", "Animation"),
        "voice_message" => ("media_voice", "Voice message"),
        "audio_file" => (
            "media_music",
            v["title"]
                .as_str()
                .or(v["file_name"].as_str())
                .unwrap_or("Audio file"),
        ),
        _ => ("media_file", v["file_name"].as_str().unwrap_or("File")),
    };
    let mut parts = Vec::new();
    if w > 0 && h > 0 && kind == "photo" {
        parts.push(format!("{w}×{h}"));
    }
    if v["duration_seconds"].is_number() {
        parts.push(run);
    }
    if let Some(size) = v[if photo {
        "photo_file_size"
    } else {
        "file_size"
    }]
    .as_u64()
    {
        parts.push(if size >= 1024 * 1024 {
            format!("{:.1} MB", size as f64 / 1048576.)
        } else if size >= 1024 {
            format!("{:.1} KB", size as f64 / 1024.)
        } else {
            format!("{size} B")
        });
    }
    generic(
        out,
        class,
        title,
        if href.is_none() { path } else { "" },
        &parts.join(", "),
        href.as_deref(),
    )
}

pub(super) fn render(out: &mut impl Write, v: &Value) -> io::Result<()> {
    if v["photo"].is_string() || v["file"].is_string() {
        return file(out, v);
    }
    if v["poll"].is_object() {
        return poll(out, &v["poll"], false);
    }
    if v["todo_list"].is_object() {
        return poll(out, &v["todo_list"], true);
    }
    let contact = &v["contact_information"];
    let point = &v["location_information"];
    let invoice = &v["invoice_information"];
    if contact.is_object() {
        let name = format!("{} {}", s(&contact["first_name"]), s(&contact["last_name"]));
        generic(
            out,
            "media_contact",
            name.trim(),
            "",
            s(&contact["phone_number"]),
            None,
        )?;
    } else if let (Some(lat), Some(lon)) = (point["latitude"].as_f64(), point["longitude"].as_f64())
    {
        let url = format!("https://maps.google.com/?q={lat},{lon}");
        generic(
            out,
            "media_location",
            v["place_name"].as_str().unwrap_or("Location"),
            s(&v["address"]),
            &format!("{lat}, {lon}"),
            Some(&url),
        )?;
    } else if invoice.is_object() {
        generic(
            out,
            "media_shop",
            s(&invoice["title"]),
            s(&invoice["description"]),
            &format!("{} {}", number(&invoice["amount"]), s(&invoice["currency"])),
            None,
        )?;
    } else if let Some(title) = v["game_title"].as_str() {
        generic(
            out,
            "media_game",
            title,
            s(&v["game_description"]),
            "Game",
            None,
        )?;
    } else if let Some(dice) = v["dice_emoji"].as_str() {
        write!(
            out,
            r#"<div class="text">{} {}</div>"#,
            esc(dice),
            number(&v["dice_value"])
        )?;
    } else if v["giveaway_information"].is_object() || v["giveaway_results"].is_object() {
        let result = v["giveaway_results"].is_object();
        let g = &v[if result {
            "giveaway_results"
        } else {
            "giveaway_information"
        }];
        let quantity = number(&g[if result { "winners_count" } else { "quantity" }]);
        let prize = if number(&g["stars"]) > 0 {
            format!("{} Stars", number(&g["stars"]))
        } else {
            format!(
                "{quantity} × Telegram Premium, {} months",
                number(&g["months"])
            )
        };
        generic(
            out,
            "media_shop",
            if result {
                "Giveaway results"
            } else {
                "Giveaway"
            },
            &prize,
            &format!("{} {}", s(&g["additional_prize"]), s(&g["until_date"])),
            None,
        )?;
    } else if let Some(stars) = v["paid_stars_amount"].as_i64() {
        generic(
            out,
            "media_shop",
            "Paid media",
            "",
            &format!("{stars} Stars"),
            None,
        )?;
    }
    Ok(())
}
