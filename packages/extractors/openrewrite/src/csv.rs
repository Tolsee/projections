//! A reader for the CSV files OpenRewrite exports its data tables as
//! (RFC 4180: quoted fields with doubled quotes, newlines inside quotes, CRLF or
//! LF), with the `# @name …` comment lines its exporters write before the header.

use anyhow::{Result, bail};

/// A CSV file: its header and its rows.
pub struct Csv {
    pub header: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// The comment lines before a CSV file's header (without their `#`), and the
/// text after them. Reading them needs no valid records, so a file can be
/// identified by them before it is parsed.
pub fn comments(text: &str) -> (Vec<String>, &str) {
    let mut text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut comments = Vec::new();
    loop {
        let line_end = text.find('\n').map_or(text.len(), |end| end + 1);
        let line = text[..line_end].trim_end_matches(['\r', '\n']);
        if let Some(comment) = line.strip_prefix('#') {
            comments.push(comment.trim().to_owned());
        } else if !line.trim().is_empty() {
            break;
        }
        if line_end == text.len() {
            return (comments, "");
        }
        text = &text[line_end..];
    }
    (comments, text)
}

pub fn parse(text: &str) -> Result<Csv> {
    let (_, text) = comments(text);
    let mut records = records(text)?.into_iter();
    let Some(header) = records.next() else {
        bail!("it has no header row");
    };
    let header: Vec<String> = header.into_iter().map(|name| name.trim().to_owned()).collect();
    let rows = records.filter(|row| !(row.len() == 1 && row[0].is_empty())).collect();
    Ok(Csv { header, rows })
}

fn records(text: &str) -> Result<Vec<Vec<String>>> {
    let mut records = Vec::new();
    let mut record = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                _ => field.push(c),
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => quoted = true,
            ',' => record.push(std::mem::take(&mut field)),
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' => {
                record.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut record));
            }
            _ => field.push(c),
        }
    }
    if quoted {
        bail!("a quoted field is never closed");
    }
    if !field.is_empty() || !record.is_empty() {
        record.push(field);
        records.push(record);
    }
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::{comments, parse};

    #[test]
    fn reads_comments_quotes_and_newlines_in_fields() {
        let text = "\u{feff}# @name org.openrewrite.java.table.MethodCalls\r\n# @group \r\nsourceFile,method\r\na.java,\"f(\"\"x\"\",\r\n  y)\"\r\nb.java,g()\n\n";
        assert_eq!(comments(text).0, ["@name org.openrewrite.java.table.MethodCalls", "@group"]);
        let csv = parse(text).unwrap();
        assert_eq!(csv.header, ["sourceFile", "method"]);
        assert_eq!(csv.rows, [vec!["a.java", "f(\"x\",\r\n  y)"], vec!["b.java", "g()"]]);
    }

    #[test]
    fn rejects_an_unclosed_quote_and_a_missing_header() {
        assert!(parse("a,b\n\"x,y\n").is_err());
        assert!(parse("# @name x\n").is_err());
    }
}
