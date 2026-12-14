use std::path::{Path, PathBuf};
use std::process::Command;

const YYLVA_GREEN: &str = "5eea8c";

// Vendor ids used by the Agents/model catalog. The values are Omarchy's
// agent asset names; the bundled desktop icons take precedence when present.
const VENDOR_ASSETS: &[(&str, &str)] = &[
    ("anthropic", "claude"),
    ("claude", "claude"),
    ("openai", "codex"),
    ("codex", "codex"),
    ("opencode", "opencode"),
    ("moonshotai", "kimi"),
    ("kimi", "kimi"),
    ("deepseek", "deepseek"),
    ("qwen", "qwen"),
    ("xai", "grok"),
    ("grok", "grok"),
    ("nvidia", "nvidia"),
    ("alibaba", "alibaba"),
    ("tencent", "tencent"),
    ("zai", "zai"),
    ("minimax", "minimax"),
    ("openrouter", "openrouter"),
    ("fireworks", "fireworks"),
    ("ollama", "ollama"),
    ("local", "local"),
    ("google", "local"),
    ("meta", "local"),
    ("mistral", "local"),
    ("amazon", "local"),
    ("bedrock", "local"),
    ("cohere", "local"),
    ("ai21", "local"),
    ("stability", "stability"),
    ("writer", "local"),
    ("baidu", "local"),
    ("bytedance", "local"),
    ("perplexity", "local"),
];

const LOCAL_ICONS: &[(&str, &str)] = &[
    ("amazon", "bedrock.svg"),
    ("bedrock", "bedrock.svg"),
    ("google", "google.svg"),
    ("meta", "meta.svg"),
    ("mistral", "mistral.svg"),
    ("moonshotai", "moonshot.svg"),
    ("kimi", "moonshot.svg"),
    ("openai", "gpt.svg"),
    ("codex", "gpt.svg"),
    ("anthropic", "claude.svg"),
    ("claude", "claude.svg"),
];

fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

fn state_home() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/state"))
}

fn data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/share"))
}

fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
}

fn cache_home() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache"))
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn hex_color(value: &str) -> Option<String> {
    (value.len() == 6 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| value.to_ascii_lowercase())
}

fn paint(value: &str) -> Option<String> {
    let value = value.trim();
    hex_color(value.strip_prefix('#').unwrap_or(value))
}

// Reuse the saved desktop choice for shell theme hooks and for launches
// without a running Qt panel. Never inherit a shell accent by accident.
fn selected_color(preferences: &str, palette: &str) -> String {
    let state: serde_json::Value = serde_json::from_str(preferences).unwrap_or_default();
    let saved = || state["resolvedAccent"].as_str().and_then(paint);
    match state["themeMode"].as_str() {
        Some("system") => {
            let from_palette = |key| {
                palette.lines().find_map(|line| {
                    let (name, value) = line.split_once('=')?;
                    if name.trim() != key {
                        return None;
                    }
                    let value = value.trim().strip_prefix('"')?.split_once('"')?.0;
                    paint(value)
                })
            };
            from_palette("accent")
                .or_else(|| from_palette("color2"))
                .or_else(saved)
                .unwrap_or_else(|| "ededed".into())
        }
        Some("custom") => saved()
            .or_else(|| state["accentCustom"].as_str().and_then(paint))
            .unwrap_or_else(|| "ededed".into()),
        _ => YYLVA_GREEN.into(),
    }
}

fn desktop_state() -> PathBuf {
    std::env::var_os("YYLVA_STATE_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.parent().is_some())
        .unwrap_or_else(|| state_home().join("omarchy/agentchat"))
}

pub(crate) fn desktop_color() -> String {
    selected_color(
        &read(&desktop_state().join("state.json")),
        &read(&state_home().join("omarchy/current/theme/colors.toml")),
    )
}

fn svg(accent: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">
  <title>yylva_</title>
  <desc>The Algiz rune, heavy and square-cut, in the selected accent with a hard slate shadow, sized like the rest of the set.</desc>
  <defs>
    <path id="logo" d="M12 5V19.5M5.5 5.5 12 12 18.5 5.5" fill="none" stroke-width="4.2" stroke-linecap="square" stroke-linejoin="miter"/>
  </defs>
  <g transform="translate(2.06 -1.39) scale(21.162)">
    <use href="#logo" stroke="#3a4652" transform="translate(0 0.378)"/>
    <use href="#logo" stroke="#{accent}"/>
  </g>
</svg>
"##
    )
}

fn write_if_changed(path: &Path, contents: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    if read(path) == contents {
        return Ok(());
    }
    // Concurrent shell widgets can notice the same theme change.
    let temporary = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4().simple()));
    std::fs::write(&temporary, contents).map_err(|error| error.to_string())?;
    std::fs::rename(&temporary, path).map_err(|error| {
        let _ = std::fs::remove_file(temporary);
        error.to_string()
    })
}

fn recolor(svg: &str, color: &str) -> String {
    let mut output = String::with_capacity(svg.len());
    let mut rest = svg;
    while !rest.is_empty() {
        let fill = rest.find("fill=\"");
        let stroke = rest.find("stroke=\"");
        let (position, prefix_len) = match (fill, stroke) {
            (Some(a), Some(b)) if a <= b => (a, 6),
            (Some(_), Some(b)) => (b, 8),
            (Some(a), None) => (a, 6),
            (None, Some(b)) => (b, 8),
            (None, None) => {
                output.push_str(rest);
                break;
            }
        };
        output.push_str(&rest[..position + prefix_len]);
        let value = &rest[position + prefix_len..];
        let Some(end) = value.find('"') else {
            output.push_str(value);
            break;
        };
        let current = &value[..end];
        if current.starts_with('#') || current == "currentColor" {
            output.push('#');
            output.push_str(color);
        } else {
            output.push_str(current);
        }
        output.push('"');
        rest = &value[end + 1..];
    }
    output
}

fn find_asset(name: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(executable) = std::env::current_exe()
        && let Some(bin) = executable.parent()
        && let Some(prefix) = bin.parent()
    {
        candidates.push(prefix.join("share/yylva/assets").join(name));
        candidates.push(prefix.join("share/yylva/qml/yylva/icons").join(name));
    }
    if let Ok(asset_dir) = std::env::var("YYLVA_ASSET_DIR") {
        candidates.push(PathBuf::from(asset_dir).join(name));
    }
    candidates.push(PathBuf::from("/usr/share/omarchy/shell/plugins/agents/assets").join(name));
    candidates.push(config_home().join("omarchy/plugins/yylva/icons").join(name));
    candidates.into_iter().find(|path| path.is_file())
}

fn vendor_source(vendor: &str) -> Option<PathBuf> {
    if let Some((_, icon)) = LOCAL_ICONS.iter().find(|(id, _)| *id == vendor)
        && let Some(path) = find_asset(icon)
    {
        return Some(path);
    }
    let asset = VENDOR_ASSETS
        .iter()
        .find(|(id, _)| *id == vendor)
        .map(|(_, asset)| *asset)?;
    find_asset(&format!("{asset}.svg"))
}

fn write_icon_map(color: &str) -> Result<usize, String> {
    let cache = cache_home().join("yylva/icons");
    std::fs::create_dir_all(&cache).map_err(|error| error.to_string())?;
    let mut map = serde_json::Map::new();
    for (vendor, _) in VENDOR_ASSETS {
        let Some(source) = vendor_source(vendor) else {
            continue;
        };
        let source_text = read(&source);
        if source_text.is_empty() {
            continue;
        }
        let painted = recolor(&source_text, color);
        let target = cache.join(format!(
            "{}-{}.svg",
            vendor.replace(|character: char| !character.is_ascii_alphanumeric(), "-"),
            color
        ));
        write_if_changed(&target, &painted)?;
        map.insert(
            (*vendor).to_owned(),
            serde_json::Value::String(target.to_string_lossy().into_owned()),
        );
    }
    let count = map.len();
    let encoded = serde_json::to_string(&serde_json::Value::Object(map))
        .map_err(|error| error.to_string())?;
    let legacy_state = desktop_state();
    let yylva_state = state_home().join("yylva");
    write_if_changed(&legacy_state.join("icon-map.json"), &encoded)?;
    write_if_changed(&yylva_state.join("icon-map.json"), &encoded)?;
    Ok(count)
}

fn hyprland_rule(accent: &str) -> String {
    format!(
        "-- Written by yylva icons: match the selected Yylva accent.\n\
         hl.window_rule({{ name = \"yylva-border\", match = {{ class = \"^(yylva|(org[.]omarchy[.])?yylva-terminal)$\" }}, border_size = 2, border_color = \"rgb({accent})\" }})\n"
    )
}

pub fn run_with_options(
    color: Option<&str>,
    app_id: &str,
    write_hypr: bool,
) -> Result<String, String> {
    apply(color, None, app_id, write_hypr)
}

pub fn apply(
    color: Option<&str>,
    theme_accent: Option<&str>,
    app_id: &str,
    write_hypr: bool,
) -> Result<String, String> {
    let launcher = match theme_accent {
        Some(value) => paint(value).ok_or("theme accent must be six hexadecimal digits")?,
        None => desktop_color(),
    };
    let accent = color.and_then(paint).unwrap_or_else(|| launcher.clone());
    let svg = svg(&launcher);
    let state = state_home().join("omarchy/current/icons");
    let standard = data_home().join("icons/hicolor/scalable/apps");
    let icon_set = read(&state_home().join("omarchy/current/icons.name"));
    let mut directories = vec![state, standard];
    if !icon_set.trim().is_empty()
        && Path::new(icon_set.trim()).file_name() == Some(icon_set.trim().as_ref())
    {
        let user_set = config_home().join("omarchy/icons").join(icon_set.trim());
        if user_set.is_dir() {
            directories.push(user_set);
        }
    }
    let mut names = vec![format!("{app_id}.svg")];
    if app_id == "yylva" {
        names.extend(
            [
                "holmgang.svg",
                "yylva-terminal.svg",
                "org.omarchy.yylva-terminal.svg",
            ]
            .map(String::from),
        );
    }
    for directory in directories {
        for name in &names {
            write_if_changed(&directory.join(name), &svg)?;
        }
    }
    if write_hypr {
        let hypr = config_home().join("hypr");
        let rule = hyprland_rule(&launcher);
        write_if_changed(&hypr.join("yylva.lua"), &rule)?;
        if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
            let _ = Command::new("hyprctl")
                .arg("eval")
                .arg(rule.lines().nth(1).unwrap_or_default())
                .output();
        }
    }
    let icons = write_icon_map(&accent)?;
    Ok(format!(
        "{app_id} launcher: #{launcher}, {icons} provider marks: #{accent}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_themes_follow_the_desktop() {
        let palette = r##"accent = "#Ab27E6""##;
        for data in [
            "",
            "not-json",
            r#"{"themeMode":"yylva-green","resolvedAccent":"ff0000"}"#,
        ] {
            assert_eq!(selected_color(data, palette), YYLVA_GREEN);
        }
        let system = r#"{"themeMode":"system","resolvedAccent":"876543"}"#;
        assert_eq!(selected_color(system, palette), "ab27e6");
        assert_eq!(selected_color(system, "invalid"), "876543");
        assert_eq!(selected_color(r#"{"themeMode":"system"}"#, ""), "ededed");
        assert_eq!(
            selected_color(
                r#"{"themeMode":"custom","resolvedAccent":"666FFF"}"#,
                palette
            ),
            "666fff"
        );
        for bad in ["bad", "abé123456", "#12345é", "ff0000);", "ffffff00"] {
            assert!(paint(bad).is_none());
        }
    }

    #[test]
    fn recolors_svg_paint_attributes() {
        let input = r##"<svg><path fill="#CB1823" stroke="#fff"/><path fill="none"/></svg>"##;
        let output = recolor(input, "31a556");
        assert!(output.contains("fill=\"#31a556\""));
        assert!(output.contains("stroke=\"#31a556\""));
        assert!(output.contains("fill=\"none\""));
    }

    #[test]
    fn themed_launcher_and_border_share_one_validated_color() {
        assert_eq!(paint("#Cb1823").unwrap(), "cb1823");
        assert_eq!(paint("012AbC").unwrap(), "012abc");
        let icon = svg("123456");
        assert!(icon.contains("<svg"));
        assert!(icon.contains("stroke=\"#123456\""));
        assert!(icon.contains("</svg>"));
        let rule = hyprland_rule("123456");
        assert!(rule.contains("class = \"^(yylva|(org[.]omarchy[.])?yylva-terminal)$\""));
        assert!(rule.contains("border_size = 2"));
        assert!(rule.contains("border_color = \"rgb(123456)\""));
    }
}
