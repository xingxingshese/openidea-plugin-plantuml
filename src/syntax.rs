//! Hand-written fast PlantUML lexer for OpenIDEA's `SyntaxProvider` (highlighting & folding).

use std::ops::Range;

use openidea_plugin::syntax::{Fold, FoldKind, Highlight, Token, bracket_folds};

const KEYWORDS: &[&str] = &[
    "actor",
    "participant",
    "boundary",
    "control",
    "entity",
    "database",
    "collections",
    "queue",
    "autonumber",
    "activate",
    "deactivate",
    "destroy",
    "return",
    "alt",
    "else",
    "opt",
    "loop",
    "par",
    "break",
    "critical",
    "group",
    "end",
    "note",
    "left",
    "right",
    "over",
    "of",
    "as",
    "class",
    "interface",
    "abstract",
    "enum",
    "struct",
    "package",
    "namespace",
    "state",
    "component",
    "node",
    "cloud",
    "folder",
    "frame",
    "rectangle",
    "usecase",
    "skinparam",
    "hide",
    "show",
    "title",
    "header",
    "footer",
    "caption",
    "legend",
    "endlegend",
    "newpage",
];

pub fn lex_highlights(text: &str) -> Vec<Token> {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut tokens = Vec::new();
    let mut i = 0;

    while i < len {
        let b = bytes[i];

        // Block comment: /' ... '/
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'\'' {
            let start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'\'' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = if i + 1 < len { i + 2 } else { len };
            tokens.push(Token { range: start..i, kind: Highlight::Comment });
            continue;
        }

        // Line comment: ' ... \n
        if b == b'\'' {
            let start = i;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            tokens.push(Token { range: start..i, kind: Highlight::Comment });
            continue;
        }

        // Double-quoted string
        if b == b'"' {
            let start = i;
            i += 1;
            while i < len && bytes[i] != b'"' && bytes[i] != b'\n' {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if i < len && bytes[i] == b'"' {
                i += 1;
            }
            tokens.push(Token { range: start..i, kind: Highlight::String });
            continue;
        }

        // @start* / @end* directives
        if b == b'@' {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            if i > start + 1 {
                tokens.push(Token { range: start..i, kind: Highlight::Macro });
            }
            continue;
        }

        // !theme / !include / !define preprocessor directives
        if b == b'!' {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            if i > start + 1 {
                tokens.push(Token { range: start..i, kind: Highlight::Attribute });
            }
            continue;
        }

        // Relationship / sequence arrows
        if let Some(arrow_end) = match_arrow(bytes, i) {
            tokens.push(Token { range: i..arrow_end, kind: Highlight::Operator });
            i = arrow_end;
            continue;
        }

        // Brackets / punctuation
        if matches!(b, b'{' | b'}' | b'[' | b']' | b'(' | b')') {
            tokens.push(Token { range: i..i + 1, kind: Highlight::Punctuation });
            i += 1;
            continue;
        }

        // Identifiers & keywords
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &text[start..i];
            if KEYWORDS.iter().any(|kw| kw.eq_ignore_ascii_case(word)) {
                tokens.push(Token { range: start..i, kind: Highlight::Keyword });
            }
            continue;
        }

        // Advance one UTF-8 character
        let ch_len = text[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        i += ch_len;
    }

    tokens
}

fn match_arrow(bytes: &[u8], start: usize) -> Option<usize> {
    const ARROWS: &[&[u8]] = &[
        b"<|--",
        b"--|>",
        b"<|..",
        b"..|>",
        b"<-->",
        b"<->",
        b"-->",
        b"<--",
        b"..>",
        b"<..",
        b"*--",
        b"--*",
        b"o--",
        b"--o",
        b"->",
        b"<-",
    ];
    for arrow in ARROWS {
        if bytes[start..].starts_with(arrow) {
            return Some(start + arrow.len());
        }
    }
    None
}

pub fn compute_folds(text: &str) -> Vec<Fold> {
    let tokens = lex_highlights(text);
    let skip: Vec<Range<usize>> = tokens
        .iter()
        .filter(|t| matches!(t.kind, Highlight::Comment | Highlight::String))
        .map(|t| t.range.clone())
        .collect();

    let mut folds = bracket_folds(text, b'{', b'}', &skip);

    // Fold @start* ... @end* blocks
    let mut block_stack: Vec<u32> = Vec::new();
    for (line_idx, line) in text.lines().enumerate() {
        let trimmed = line.trim_start().to_ascii_lowercase();
        let line_no = line_idx as u32;
        if trimmed.starts_with("@start") {
            block_stack.push(line_no);
        } else if trimmed.starts_with("@end")
            && let Some(start_line) = block_stack.pop()
            && line_no > start_line
        {
            folds.push(Fold {
                start_line,
                end_line: line_no,
                kind: FoldKind::Region,
            });
        }
    }

    // Fold multi-line block comments
    for token in &tokens {
        if token.kind == Highlight::Comment {
            let start_line = text[..token.range.start].bytes().filter(|&b| b == b'\n').count() as u32;
            let end_line = text[..token.range.end].bytes().filter(|&b| b == b'\n').count() as u32;
            if end_line > start_line {
                folds.push(Fold {
                    start_line,
                    end_line,
                    kind: FoldKind::Comment,
                });
            }
        }
    }

    folds
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_comments_directives_keywords_and_arrows() {
        let src = "@startuml\n!theme cerulean\n' line comment\n/' block\ncomment '/\nactor Bob\nBob -> Alice : \"hi\"\n@enduml\n";
        let tokens = lex_highlights(src);
        assert!(tokens.iter().any(|t| t.kind == Highlight::Macro && &src[t.range.clone()] == "@startuml"));
        assert!(tokens.iter().any(|t| t.kind == Highlight::Attribute && &src[t.range.clone()] == "!theme"));
        assert!(tokens.iter().any(|t| t.kind == Highlight::Comment && src[t.range.clone()].starts_with("' line")));
        assert!(tokens.iter().any(|t| t.kind == Highlight::Comment && src[t.range.clone()].starts_with("/' block")));
        assert!(tokens.iter().any(|t| t.kind == Highlight::Keyword && &src[t.range.clone()] == "actor"));
        assert!(tokens.iter().any(|t| t.kind == Highlight::Operator && &src[t.range.clone()] == "->"));
        assert!(tokens.iter().any(|t| t.kind == Highlight::String && &src[t.range.clone()] == "\"hi\""));

        let folds = compute_folds(src);
        assert!(folds.iter().any(|f| f.kind == FoldKind::Region && f.start_line == 0 && f.end_line == 7));
        assert!(folds.iter().any(|f| f.kind == FoldKind::Comment && f.start_line == 3 && f.end_line == 4));
    }
}
