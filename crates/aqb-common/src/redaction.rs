/// Replace absolute Unix/Windows paths in engine or tool error output with a
/// stable placeholder so local installation paths never reach API DTOs, logs,
/// job results or the Web UI.
pub fn redact_absolute_paths(message: &str) -> String {
    let chars: Vec<char> = message.chars().collect();
    let mut output = String::with_capacity(message.len());
    let mut index = 0;
    while index < chars.len() {
        if is_path_start(&chars, index) {
            let end = path_end(&chars, index);
            if end > index {
                output.push_str("<路径>");
                index = end;
                continue;
            }
        }
        output.push(chars[index]);
        index += 1;
    }
    output
}

fn is_delimiter(character: char) -> bool {
    character.is_whitespace()
        || matches!(
            character,
            '"' | '\'' | '`' | '(' | '[' | '{' | '=' | ',' | ';' | ':'
        )
}

fn is_path_start(chars: &[char], index: usize) -> bool {
    if index > 0 && !is_delimiter(chars[index - 1]) {
        return false;
    }
    let character = chars[index];
    if character == '/' {
        return index + 1 < chars.len()
            && !chars[index + 1].is_whitespace()
            && chars[index + 1] != '/';
    }
    if character == '~' {
        return index + 1 < chars.len() && chars[index + 1] == '/';
    }
    if character == '\\' {
        return index + 1 < chars.len() && chars[index + 1] == '\\';
    }
    character.is_ascii_alphabetic()
        && index + 2 < chars.len()
        && chars[index + 1] == ':'
        && matches!(chars[index + 2], '\\' | '/')
}

fn path_end(chars: &[char], start: usize) -> usize {
    let quoted = start > 0 && matches!(chars[start - 1], '"' | '\'' | '`');
    let quote = quoted.then(|| chars[start - 1]);
    let mut index = start;
    while index < chars.len() {
        let character = chars[index];
        if character == '\n' || character == '\r' {
            break;
        }
        if let Some(quote) = quote {
            if character == quote {
                break;
            }
        } else if character.is_whitespace() || matches!(character, '"' | '\'' | '`') {
            break;
        }
        index += 1;
    }
    index
}

#[cfg(test)]
mod tests {
    use super::redact_absolute_paths;

    #[test]
    fn removes_unix_windows_unc_and_quoted_absolute_paths() {
        let message = "Error opening /home/alice/tessdata/chi_sim.traineddata \
                       and C:\\Users\\alice\\AppData\\x.png \
                       and \\\\server\\share\\file.txt \
                       and \"/tmp/My Folder/file.pdf\"";
        let redacted = redact_absolute_paths(message);
        assert!(!redacted.contains("alice"));
        assert!(!redacted.contains("server"));
        assert!(!redacted.contains("/tmp"));
        assert!(redacted.contains("<路径>"));
    }

    #[test]
    fn leaves_relative_paths_and_ordinary_text_unchanged() {
        assert_eq!(
            redact_absolute_paths("relative/path/file.pdf and http://localhost:1234/v1"),
            "relative/path/file.pdf and http://localhost:1234/v1"
        );
    }
}
