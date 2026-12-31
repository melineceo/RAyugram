//! Build-time equivalent of style::palette::compute and window_theme::loadColorScheme.
use std::{collections::BTreeMap, env, error::Error, fmt::Write, fs, path::PathBuf};

const BASE: &str = ".upstream/AyuGramDesktop/Telegram/lib_ui/ui/colors.palette";
const THEMES: [&str; 3] = [
    "assets/colors/day-blue.palette",
    "assets/colors/night.palette",
    "assets/colors/night-green.palette",
];

fn entries(path: &str) -> Result<Vec<(String, String)>, Box<dyn Error>> {
    println!("cargo:rerun-if-changed={path}");
    let mut result = Vec::new();
    for (i, line) in fs::read_to_string(path)?.lines().enumerate() {
        let line = line.split("//").next().unwrap().trim();
        if line.is_empty() {
            continue;
        }
        let (key, value) = line
            .strip_suffix(';')
            .and_then(|s| s.split_once(':'))
            .ok_or_else(|| format!("{path}:{}: malformed palette entry", i + 1))?;
        result.push((key.trim().to_owned(), value.trim().to_owned()));
    }
    Ok(result)
}

fn literal(value: &str) -> Option<u32> {
    let hex = value.strip_prefix('#')?;
    let n = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        6 => Some((n << 8) | 255),
        8 => Some(n),
        _ => None,
    }
}

type Palette = BTreeMap<String, (u32, String)>;

fn resolve(
    base: &[(String, String)],
    theme: &[(String, String)],
    ignored: &[String],
    accent: bool,
) -> Result<Palette, Box<dyn Error>> {
    let mut loaded = Palette::new();
    let mut unsupported = BTreeMap::<&str, &str>::new();
    for (name, expr) in theme {
        let expr = unsupported.get(expr.as_str()).copied().unwrap_or(expr);
        if !base.iter().any(|(key, _)| key == name) {
            unsupported.insert(name, expr);
            continue;
        }
        if let Some(v) = literal(expr)
            .map(|v| (v, name.clone()))
            .or_else(|| loaded.get(expr).cloned())
        {
            loaded.insert(name.clone(), v);
        }
    }
    let mut defaults = BTreeMap::new();
    let mut result = Palette::new();
    for (name, expr) in base {
        let (default, fallback) = expr
            .split_once('|')
            .map_or((expr.as_str(), None), |(d, f)| (d.trim(), Some(f.trim())));
        let rgb = literal(default)
            .or_else(|| defaults.get(default).copied())
            .ok_or_else(|| format!("Unknown role {default} used by {name}"))?;
        defaults.insert(name.clone(), rgb);
        let fallback = fallback.or_else(|| (!default.starts_with('#')).then_some(default));
        let inherited = loaded
            .get(name)
            .cloned()
            .or_else(|| fallback.and_then(|f| loaded.get(f).cloned()));
        let is_loaded = inherited.is_some() || (accent && !ignored.contains(name));
        let value = inherited.unwrap_or_else(|| (rgb, name.clone()));
        if is_loaded {
            loaded.insert(name.clone(), value.clone());
        }
        result.insert(name.clone(), value);
    }
    Ok(result)
}

pub fn generate() -> Result<(), Box<dyn Error>> {
    const SOURCE: &str =
        ".upstream/AyuGramDesktop/Telegram/SourceFiles/window/themes/window_themes_embedded.cpp";
    println!("cargo:rerun-if-changed={SOURCE}");
    let source = fs::read_to_string(SOURCE)?;
    let ignored: Vec<_> = source
        .split_once("const auto kColorizeIgnoredKeys")
        .ok_or("Missing colorizer exclusions")?
        .1
        .split("} };")
        .next()
        .unwrap()
        .lines()
        .filter_map(|l| {
            l.split_once("qstr(\"")
                .and_then(|(_, v)| v.split_once("\")"))
                .map(|(s, _)| s.to_owned())
        })
        .collect();
    let base = entries(BASE)?;
    let mut files = vec![Vec::new()];
    for path in THEMES {
        files.push(entries(path)?);
    }
    let plain = files
        .iter()
        .map(|f| resolve(&base, f, &ignored, false))
        .collect::<Result<Vec<_>, _>>()?;
    let accented = files
        .iter()
        .map(|f| resolve(&base, f, &ignored, true))
        .collect::<Result<Vec<_>, _>>()?;
    let mut code = String::from("fn role_index(key:&str)->usize {match key {\n");
    for (i, key) in plain[0].keys().enumerate() {
        writeln!(code, "{key:?} => {i},")?;
    }
    code.push_str("_=>panic!(\"Unknown AyuGram palette role: {key}\"),}}\n");
    writeln!(code, "const RGBA:[[u32;{}];4]=[", plain[0].len())?;
    for theme in &plain {
        code.push('[');
        for (v, _) in theme.values() {
            write!(code, "0x{v:08x},")?;
        }
        code.push_str("],\n");
    }
    code.push_str("];\n");
    writeln!(
        code,
        "const ACCENT_BASE:[[(u32,&str);{}];4]=[",
        plain[0].len()
    )?;
    for theme in &accented {
        code.push('[');
        for (v, key) in theme.values() {
            write!(code, "(0x{v:08x},{key:?}),")?;
        }
        code.push_str("],\n");
    }
    code.push_str("];\n");
    writeln!(code, "const ACCENT_IGNORED:&[&str]=&{ignored:?};")?;
    // Keep the desktop order, inherited role and explanation in the editor,
    // while retaining the compact alphabetically indexed table in painters.
    let source = fs::read_to_string(BASE)?;
    let indices: BTreeMap<_,_> = plain[0].keys().enumerate().map(|(i,k)|(k.as_str(),i)).collect();
    code.push_str("pub(crate) const ROLES:&[(&str,usize,Option<usize>,&str)] = &[\n");
    for line in source.lines() {
        let (rule,desc)=line.split_once("//").unwrap_or((line,""));
        let Some((key,expr))=rule.split_once(':') else {continue};
        let key=key.trim();
        let source=expr.trim().trim_end_matches(';').split('|').next_back().unwrap().trim();
        let fallback=indices.get(source).copied();
        writeln!(code,"({key:?},{},{fallback:?},{:?}),",indices[key],desc.trim())?;
    }
    code.push_str("];\n");
    const NAMES:&str=".upstream/AyuGramDesktop/Telegram/SourceFiles/window/themes/window_themes_generate_name.cpp";
    println!("cargo:rerun-if-changed={NAMES}");
    let text=fs::read_to_string(NAMES)?;
    for (name,field) in [("kAdjectives","ADJECTIVES"),("kSubjectives","NOUNS"),("kColors","COLORS")] {
        let block=text.split_once(&format!("const auto {name} = ")).ok_or("Missing theme name data")?.1
            .split_once("};").ok_or("Incomplete theme names")?.0;
        let ty=if name=="kColors"{"(u32,&str)"}else{"&str"};
        writeln!(code,"pub(crate) const THEME_{field}:&[{ty}]=&[")?;
        for line in block.lines().filter(|l|!l.trim_start().starts_with("//")) {
            if let Some(word)=line.split('"').nth(1){
                if name=="kColors"{
                    let value=line.split_once("0x").and_then(|v|v.1.split_once('U')).ok_or("Theme color")?.0;
                    writeln!(code,"(0x{value},{word:?}),")?;
                }else{writeln!(code,"{word:?},")?;}
            }
        }
        code.push_str("];\n");
    }
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("ayu_palette.rs"),
        code,
    )?;
    Ok(())
}
