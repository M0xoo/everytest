//! What is in a mail.

use everytest_plugin_sdk::Pattern;
use everytest_service_sdk::Message;
use mail_parser::{MessageParser, PartKind, decoders::html::html_to_text};
use serde_json::{Value, json};

/// How much of a text the report of a failure shows.
const SHOWN: usize = 300;

#[derive(Clone)]
pub struct Mail {
    /// Whom the app sent it to, also those who are not named in the mail.
    pub to: Vec<String>,
    pub links: Vec<String>,
    pub body: Value,
}

impl Mail {
    pub fn new(from: &str, to: Vec<String>, data: &[u8]) -> Self {
        let parser = MessageParser::default();
        let Some(message) = parser.parse(data) else {
            return Self { body: json!({ "from": from, "to": to.join(", ") }), to, links: Vec::new() };
        };
        let author = message.from().and_then(|from| from.first()?.address());
        let text: String = message.text_bodies().collect();
        let html: String =
            message.html_body().filter(|part| matches!(part.kind(), PartKind::Html)).filter_map(|part| part.text()).collect();
        let links = links(&text, &html);
        let attachments: Vec<_> =
            message.attachments().map(|part| json!({ "name": part.attachment_name(), "size": part.decoded_len() })).collect();
        let mut body = json!({
            "from": author.unwrap_or(from),
            "to": to.join(", "),
            "subject": message.subject().unwrap_or_default(),
            "text": text.trim_end(),
            "links": links,
            "attachments": attachments,
        });
        if !html.is_empty() {
            body["html"] = html.into();
        }
        Self { to, links, body }
    }

    pub fn is_to(&self, address: &str) -> bool {
        self.to.iter().any(|to| to.eq_ignore_ascii_case(address))
    }

    /// Without the HTML, and with only the beginning of a long text.
    pub fn short(&self) -> Message {
        let field = |name: &str| self.body[name].as_str().unwrap_or_default();
        let text = match field("text").char_indices().nth(SHOWN) {
            Some((end, _)) => format!("{}…", &field("text")[..end]),
            None => field("text").to_owned(),
        };
        let body = json!({ "from": field("from"), "subject": field("subject"), "text": text });
        Message { to: self.to.join(", "), body }
    }
}

/// Where the links of a mail lead, those of its text only if it has no HTML.
fn links(text: &str, html: &str) -> Vec<String> {
    let find = |regex: &str, text: &str| -> Vec<String> {
        let pattern = Pattern::parse(&json!({ "regex": regex, "flags": "i" }), false);
        let found = pattern.map(|pattern| pattern.find(text)).unwrap_or_default();
        found.into_iter().map(|(start, end)| text[start..end].to_owned()).collect()
    };
    if html.is_empty() {
        let links = find(r#"\bhttps?:\/\/[^\s<>"]+"#, text);
        // What ends a sentence is no part of the link.
        return links
            .iter()
            .map(|link| link.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '\'']).to_owned())
            .collect();
    }
    let links = find(r#"<a\s[^>]*?\bhref\s*=\s*("[^"]*"|'[^']*')"#, html);
    let links = links.iter().filter_map(|found| {
        let quote = found.chars().last()?;
        let link = found[..found.len() - 1].rsplit(quote).next()?;
        Some(html_to_text(link).trim().to_owned())
    });
    links.filter(|link| link.contains("://")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mail_is_read_as_a_person_sees_it() {
        let data = concat!(
            "From: Shop <shop@example.com>\r\nTo: Ada <ada@example.com>\r\nSubject: =?utf-8?Q?Willkommen_=E2=98=BA?=\r\n",
            "MIME-Version: 1.0\r\nContent-Type: multipart/alternative; boundary=x\r\n\r\n",
            "--x\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nHello Ada\r\n",
            "--x\r\nContent-Type: text/html; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n",
            "<a class=3D\"b\" href=3D\"https://example.com/in?a=3D1&amp;b=3D=\r\n2\">Go</a> <a href=3D'mailto:x@example.com'>x</a>\r\n--x--\r\n",
        );
        let mail = Mail::new("bounce@example.com", vec!["ada@example.com".into(), "bob@example.com".into()], data.as_bytes());
        assert_eq!(mail.body["from"], "shop@example.com");
        assert_eq!(mail.body["to"], "ada@example.com, bob@example.com");
        assert_eq!(mail.body["subject"], "Willkommen ☺");
        assert_eq!(mail.body["text"], "Hello Ada");
        assert_eq!(mail.links, ["https://example.com/in?a=1&b=2"]);
        assert!(mail.is_to("Bob@example.com"));
    }

    #[test]
    fn a_link_in_a_text_ends_before_the_sentence_does() {
        let mail = Mail::new(
            "a@example.com",
            vec!["b@example.com".into()],
            b"Subject: x\r\n\r\nOpen https://example.com/a?b=c. Bye!\r\n",
        );
        assert_eq!(mail.links, ["https://example.com/a?b=c"]);
        assert_eq!(mail.body["from"], "a@example.com");
        assert_eq!(mail.body.get("html"), None);
    }
}
