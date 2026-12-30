use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CompletionKind {
    Keyword,
    Snippet,
    Theme,
    Directive,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompletionItem {
    pub label: String,
    pub kind: CompletionKind,
    pub insert_text: String,
    pub detail: String,
}

struct CompletionEntry {
    label: &'static str,
    kind: CompletionKind,
    insert_text: &'static str,
    detail: &'static str,
}

const GENERAL_COMPLETIONS: &[CompletionEntry] = &[
    CompletionEntry {
        label: "@startuml",
        kind: CompletionKind::Directive,
        insert_text: "@startuml\n$0\n@enduml",
        detail: "Start a PlantUML diagram block",
    },
    CompletionEntry {
        label: "@enduml",
        kind: CompletionKind::Directive,
        insert_text: "@enduml",
        detail: "End a PlantUML diagram block",
    },
    CompletionEntry {
        label: "@startmindmap",
        kind: CompletionKind::Directive,
        insert_text: "@startmindmap\n* ${1:Root}\n** $0\n@endmindmap",
        detail: "Start a MindMap diagram",
    },
    CompletionEntry {
        label: "@endmindmap",
        kind: CompletionKind::Directive,
        insert_text: "@endmindmap",
        detail: "End a MindMap diagram",
    },
    CompletionEntry {
        label: "@startgantt",
        kind: CompletionKind::Directive,
        insert_text: "@startgantt\n[${1:Task}] lasts ${2:5} days\n@endgantt",
        detail: "Start a Gantt chart",
    },
    CompletionEntry {
        label: "@startjson",
        kind: CompletionKind::Directive,
        insert_text: "@startjson\n{\n  \"$0\": true\n}\n@endjson",
        detail: "Start a JSON visualization diagram",
    },
    CompletionEntry {
        label: "!theme",
        kind: CompletionKind::Directive,
        insert_text: "!theme ${1:cerulean}",
        detail: "Apply a built-in PlantUML visual theme",
    },
    CompletionEntry {
        label: "!include",
        kind: CompletionKind::Directive,
        insert_text: "!include ${1:common.iuml}",
        detail: "Include another PlantUML file or URL",
    },
    CompletionEntry {
        label: "actor",
        kind: CompletionKind::Keyword,
        insert_text: "actor ${1:User}",
        detail: "Declare an actor participant",
    },
    CompletionEntry {
        label: "participant",
        kind: CompletionKind::Keyword,
        insert_text: "participant ${1:Service}",
        detail: "Declare a sequence diagram participant",
    },
    CompletionEntry {
        label: "boundary",
        kind: CompletionKind::Keyword,
        insert_text: "boundary ${1:Gateway}",
        detail: "Declare a boundary participant",
    },
    CompletionEntry {
        label: "control",
        kind: CompletionKind::Keyword,
        insert_text: "control ${1:Controller}",
        detail: "Declare a control participant",
    },
    CompletionEntry {
        label: "entity",
        kind: CompletionKind::Keyword,
        insert_text: "entity ${1:Entity}",
        detail: "Declare an entity participant",
    },
    CompletionEntry {
        label: "database",
        kind: CompletionKind::Keyword,
        insert_text: "database ${1:DB}",
        detail: "Declare a database participant",
    },
    CompletionEntry {
        label: "collections",
        kind: CompletionKind::Keyword,
        insert_text: "collections ${1:Items}",
        detail: "Declare a collections participant",
    },
    CompletionEntry {
        label: "queue",
        kind: CompletionKind::Keyword,
        insert_text: "queue ${1:Topic}",
        detail: "Declare a message queue participant",
    },
    CompletionEntry {
        label: "autonumber",
        kind: CompletionKind::Keyword,
        insert_text: "autonumber",
        detail: "Automatically number sequence messages",
    },
    CompletionEntry {
        label: "activate",
        kind: CompletionKind::Keyword,
        insert_text: "activate ${1:Service}",
        detail: "Activate participant lifeline",
    },
    CompletionEntry {
        label: "deactivate",
        kind: CompletionKind::Keyword,
        insert_text: "deactivate ${1:Service}",
        detail: "Deactivate participant lifeline",
    },
    CompletionEntry {
        label: "alt",
        kind: CompletionKind::Snippet,
        insert_text: "alt ${1:success}\n  $0\nelse ${2:failure}\nend",
        detail: "Alternative branch block",
    },
    CompletionEntry {
        label: "opt",
        kind: CompletionKind::Snippet,
        insert_text: "opt ${1:condition}\n  $0\nend",
        detail: "Optional sequence block",
    },
    CompletionEntry {
        label: "loop",
        kind: CompletionKind::Snippet,
        insert_text: "loop ${1:every item}\n  $0\nend",
        detail: "Loop sequence block",
    },
    CompletionEntry {
        label: "group",
        kind: CompletionKind::Snippet,
        insert_text: "group ${1:Label}\n  $0\nend",
        detail: "Custom grouped message block",
    },
    CompletionEntry {
        label: "note left",
        kind: CompletionKind::Snippet,
        insert_text: "note left: ${1:Note text}",
        detail: "Attach note to the left of previous element",
    },
    CompletionEntry {
        label: "note right",
        kind: CompletionKind::Snippet,
        insert_text: "note right: ${1:Note text}",
        detail: "Attach note to the right of previous element",
    },
    CompletionEntry {
        label: "note over",
        kind: CompletionKind::Snippet,
        insert_text: "note over ${1:Participant}: ${2:Note text}",
        detail: "Attach note over participant(s)",
    },
    CompletionEntry {
        label: "class",
        kind: CompletionKind::Snippet,
        insert_text: "class ${1:ClassName} {\n  $0\n}",
        detail: "Declare a class block",
    },
    CompletionEntry {
        label: "interface",
        kind: CompletionKind::Snippet,
        insert_text: "interface ${1:InterfaceName} {\n  $0\n}",
        detail: "Declare an interface block",
    },
    CompletionEntry {
        label: "enum",
        kind: CompletionKind::Snippet,
        insert_text: "enum ${1:EnumName} {\n  $0\n}",
        detail: "Declare an enum block",
    },
    CompletionEntry {
        label: "package",
        kind: CompletionKind::Snippet,
        insert_text: "package \"${1:Package}\" {\n  $0\n}",
        detail: "Group elements inside a package",
    },
    CompletionEntry {
        label: "state",
        kind: CompletionKind::Keyword,
        insert_text: "state ${1:StateName}",
        detail: "Declare a state machine state",
    },
    CompletionEntry {
        label: "component",
        kind: CompletionKind::Keyword,
        insert_text: "component [${1:Component}]",
        detail: "Declare a component",
    },
    CompletionEntry {
        label: "skinparam",
        kind: CompletionKind::Keyword,
        insert_text: "skinparam ${1:backgroundColor} ${2:#FFFFFF}",
        detail: "Customize PlantUML styling parameter",
    },
    CompletionEntry {
        label: "title",
        kind: CompletionKind::Keyword,
        insert_text: "title ${1:Diagram Title}",
        detail: "Set diagram title",
    },
    CompletionEntry {
        label: "newpage",
        kind: CompletionKind::Keyword,
        insert_text: "newpage ${1:Next Page}",
        detail: "Split diagram into a new page",
    },
];

const BUILTIN_THEMES: &[(&str, &str)] = &[
    ("aws-orange", "AWS-inspired orange accent theme"),
    ("blueprint", "Technical blueprint dark-blue theme"),
    ("cerulean", "Clean blue corporate theme"),
    ("cerulean-outline", "Outlined variant of cerulean theme"),
    ("cyborg", "Dark high-contrast theme"),
    ("cyborg-outline", "Outlined dark high-contrast theme"),
    ("hacker", "Terminal green-on-dark theme"),
    ("lightgray", "Soft neutral gray theme"),
    ("mars", "Warm terracotta red theme"),
    ("materia", "Material Design inspired theme"),
    ("materia-outline", "Outlined Material Design theme"),
    ("minty", "Fresh mint pastel theme"),
    ("plain", "Minimal monochrome theme"),
    ("reddress-darkblue", "Dark blue enterprise theme"),
    ("sandstone", "Warm sandstone neutral theme"),
    ("silver", "Metallic light gray theme"),
    ("sketchy", "Hand-drawn sketchy aesthetic"),
    ("sketchy-outline", "Outlined hand-drawn theme"),
    ("spacelab", "Subtle slate and blue theme"),
    ("superhero", "Dark slate with vibrant orange accents"),
    ("united", "Ubuntu-inspired orange and aubergine theme"),
    ("vibrant", "Bright high-saturation theme"),
];

/// Returns context-aware PlantUML completions for a zero-based `(line, character)` cursor.
pub fn provide_completions(source: &str, line: usize, character: usize) -> Vec<CompletionItem> {
    let current_line = source.lines().nth(line).unwrap_or("");
    let prefix_line = slice_up_to_char(current_line, character);
    let trimmed_start = prefix_line.trim_start();

    // Context 1: `!theme <prefix>` -> complete built-in PlantUML theme names.
    if let Some(after_theme) = strip_theme_directive(trimmed_start) {
        let theme_prefix = after_theme.trim_start().to_ascii_lowercase();
        return BUILTIN_THEMES
            .iter()
            .filter(|(name, _)| theme_prefix.is_empty() || name.starts_with(&theme_prefix))
            .map(|(name, desc)| CompletionItem {
                label: (*name).to_string(),
                kind: CompletionKind::Theme,
                insert_text: (*name).to_string(),
                detail: (*desc).to_string(),
            })
            .collect();
    }

    // Context 2: General PlantUML directives & keywords.
    let token_prefix = extract_token_prefix(prefix_line).to_ascii_lowercase();
    GENERAL_COMPLETIONS
        .iter()
        .filter(|entry| {
            token_prefix.is_empty() || entry.label.to_ascii_lowercase().starts_with(&token_prefix)
        })
        .map(|entry| CompletionItem {
            label: entry.label.to_string(),
            kind: entry.kind,
            insert_text: entry.insert_text.to_string(),
            detail: entry.detail.to_string(),
        })
        .collect()
}

fn slice_up_to_char(s: &str, char_idx: usize) -> &str {
    match s.char_indices().nth(char_idx) {
        Some((byte_idx, _)) => &s[..byte_idx],
        None => s,
    }
}

fn strip_theme_directive(trimmed_line: &str) -> Option<&str> {
    let lower = trimmed_line.to_ascii_lowercase();
    if lower.starts_with("!theme ") || lower.starts_with("!theme\t") {
        Some(&trimmed_line[6..])
    } else {
        None
    }
}

fn extract_token_prefix(prefix_line: &str) -> &str {
    let bytes = prefix_line.as_bytes();
    let mut start = bytes.len();
    while start > 0 {
        let b = bytes[start - 1];
        if b.is_ascii_alphanumeric() || b == b'@' || b == b'!' || b == b'_' || b == b'-' {
            start -= 1;
        } else {
            break;
        }
    }
    &prefix_line[start..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completes_core_directives_and_keywords() {
        let at_items = provide_completions("@st", 0, 3);
        assert!(at_items.iter().any(|i| i.label == "@startuml"));

        let part_items = provide_completions("  part", 0, 6);
        assert!(part_items.iter().any(|i| i.label == "participant"));

        let auto_items = provide_completions("auto", 0, 4);
        assert!(auto_items.iter().any(|i| i.label == "autonumber"));

        let theme_dir = provide_completions("!th", 0, 3);
        assert!(theme_dir.iter().any(|i| i.label == "!theme"));
    }

    #[test]
    fn completes_builtin_themes_after_theme_directive() {
        let themes = provide_completions("!theme cer", 0, 10);
        assert!(themes.iter().any(|i| i.label == "cerulean"));
        assert!(themes.iter().any(|i| i.label == "cerulean-outline"));
        assert!(!themes.iter().any(|i| i.label == "cyborg"));
    }
}
