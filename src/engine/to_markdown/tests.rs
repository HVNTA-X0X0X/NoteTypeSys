//! The files and expected words are MarkItDown's own (MIT).

use super::*;

fn file(name: &str) -> Vec<u8> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/markdown/");
    std::fs::read(format!("{dir}{name}")).unwrap()
}

fn has(name: &str, words: &[&str], not: &[&str]) -> Converted {
    let c = convert(name, &file(name)).unwrap();
    for w in words {
        assert!(
            c.markdown.contains(w),
            "{name} lacks {w:?}:\n{}",
            c.markdown
        );
    }
    for w in not {
        assert!(!c.markdown.contains(w), "{name} has {w:?}");
    }
    c
}

#[test]
fn office_files() {
    let ids = [
        "6ff4173b-42a5-4784-9b19-f49caff4d93d",
        "affc7dad-52dc-4b98-9b5d-51e65d8a8ad0",
    ];
    let sheet = "## 09060124-b5e7-4717-9d07-3c046eb";
    has("test.xlsx", &[sheet, ids[0], ids[1]], &[]);
    has("test.xls", &[sheet, ids[0], ids[1]], &[]);
    has(
        "test.docx",
        &[
            "314b0a30-5b04-470b-b9f7-eed2c2bec74a",
            "49e168b7-d2ae-407f-a055-2167576f39a1",
            "# d666f1f7-46cb-42bd-9a39-9a39cf2a509f",
            "# Abstract",
            "# Introduction",
        ],
        &[],
    );
    has(
        "test.pptx",
        &[
            "# AutoGen: Enabling Next-Gen LLM Applications via Multi-Agent Conversation",
            "2cdda5c8-e50e-4db4-b5f0-9722a649f455",
            "04191ea8-5c73-4215-a1d3-1cfb43aaaf12",
            "44bf7d06-5e7a-4a40-a2e1-a2e42ef28c8a",
            "1b92870d-e3b5-4e65-8153-919f4ff45592",
            "### Chart: a3f6004b-6f4f-4ea8-bee3-3741f4dc385f",
            "| 2003 | 2003 |",
            "![This phrase of the caption is Human-written.](Picture4.jpg)",
        ],
        &[],
    );
    has(
        "pptx_empty_title_run.pptx",
        &[
            "Text after empty shape",
            "Preserved body text",
            "### Notes:\nPreserved speaker notes",
        ],
        &["Preserved slide title", "None"],
    );
}

#[test]
fn mail_books_and_notebooks() {
    let c = has(
        "test_outlook_msg.msg",
        &[
            "test.sender@example.com",
            "**To:** test.recipient@example.com",
            "**Subject:** Test Email Message",
            "## Content\n\nThis is the body of the test email message",
        ],
        &[],
    );
    assert_eq!(c.title, "Test Email Message");
    has(
        "test.epub",
        &[
            "**Authors:** Test Author",
            "# Chapter 1: Test Content",
            "This is a **test** paragraph with some formatting",
            "- A bullet point\n- Another point",
            "*different* style",
            "> This is a blockquote for testing",
        ],
        &[],
    );
    let c = has(
        "test_notebook.ipynb",
        &[
            "# Test Notebook",
            "```python\n",
            "print(\"markitdown\")",
            "## Code Cell Below",
        ],
        &["nbformat"],
    );
    assert_eq!(c.title, "Test Notebook");
    has(
        "test_mskanji.csv",
        &[
            "| 名前 | 年齢 | 住所 |\n| --- | --- | --- |",
            "| 髙橋淳 | 35 | 名古屋 |",
        ],
        &[],
    );
}

#[test]
fn words_of_a_justified_pdf_stay_apart() {
    has(
        "test.pdf",
        &[
            "Large language models (LLMs) are becoming a crucial building block in developing powerful *agents*",
            "While there is contemporaneous exploration of multi-agent approaches",
        ],
        &["Largelanguage"],
    );
}

#[test]
fn feeds_and_tables() {
    let rss = r#"<rss><channel><title>News</title><item><title>One</title>
        <link>https://example.com/1</link><description>&lt;p&gt;It &lt;b&gt;works&lt;/b&gt;&lt;/p&gt;</description>
        </item></channel></rss>"#;
    let c = convert("a.xml", rss.as_bytes()).unwrap();
    assert_eq!(c.title, "News");
    assert!(c.markdown.contains("## One"), "{}", c.markdown);
    assert!(c.markdown.contains("It **works**"), "{}", c.markdown);
    let c = convert("a.xml", b"<a>1</a>").unwrap();
    assert_eq!(c.markdown, "```xml\n<a>1</a>\n```");
    let c = convert("a.csv", "Größe;x|y\n1,5;2\n".as_bytes()).unwrap();
    assert_eq!(c.markdown, "| Größe | x\\|y |\n| --- | --- |\n| 1,5 | 2 |");
}

#[test]
fn a_zip_has_each_file_and_damaged_ones_do_no_harm() {
    use std::io::Write;
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let how = zip::write::SimpleFileOptions::default();
    for name in ["test.epub", "test.xlsx"] {
        z.start_file(format!("in/{name}"), how).unwrap();
        z.write_all(&file(name)).unwrap();
    }
    z.start_file("bad.pptx", how).unwrap();
    z.write_all(b"nothing").unwrap();
    let all = z.finish().unwrap().into_inner();
    let c = convert("all.zip", &all).unwrap();
    assert!(c.markdown.contains("## File: in/test.epub"));
    assert!(c.markdown.contains("6ff4173b-42a5-4784-9b19-f49caff4d93d"));
    assert!(!c.markdown.contains("bad.pptx"));
    for name in [
        "test.docx",
        "test.xls",
        "test.pptx",
        "test_outlook_msg.msg",
        "test.epub",
    ] {
        let whole = file(name);
        for i in 0..24 {
            let mut b = whole.clone();
            b.truncate(whole.len() * (i + 1) / 24);
            for k in (i * 7..b.len()).step_by(997) {
                b[k] ^= 0x5a;
            }
            let _ = convert(name, &b);
        }
    }
}

/// Objects inside objects, many thousand levels deep, once overflowed the stack and ended the app.
#[test]
fn a_pdf_nested_without_end_is_survived() {
    let deep = 60_000;
    let nested = [
        "[".repeat(deep) + &"]".repeat(deep),
        "<</A ".repeat(deep) + "1" + &">>".repeat(deep),
        "<< ".repeat(deep),
    ];
    for nested in nested {
        let objects = [
            format!("<< /Type /Catalog /Pages 2 0 R /X {nested} >>"),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>".into(),
        ];
        let mut pdf = String::from("%PDF-1.4\n");
        let mut table = String::from("xref\n0 4\n0000000000 65535 f \n");
        for (i, object) in objects.iter().enumerate() {
            table += &format!("{:010} 00000 n \n", pdf.len());
            pdf += &format!("{} 0 obj\n{object}\nendobj\n", i + 1);
        }
        let start = pdf.len();
        pdf += &format!("{table}trailer << /Size 4 /Root 1 0 R >>\nstartxref\n{start}\n%%EOF");
        assert!(convert("deep.pdf", pdf.as_bytes()).is_err());
    }
}

fn zip_of(parts: &[(String, Vec<u8>)]) -> Vec<u8> {
    use std::io::Write;
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in parts {
        let how = zip::write::SimpleFileOptions::default();
        z.start_file(name.as_str(), how).unwrap();
        z.write_all(bytes).unwrap();
    }
    z.finish().unwrap().into_inner()
}

#[test]
fn short_rows_are_filled_up_only_as_far_as_that_is_sensible() {
    assert_eq!(
        table(&[vec!["a"], vec!["b", "c"]]),
        "| a |  |\n| --- | --- |\n| b | c |\n"
    );
    let mut rows = vec![vec!["x"]; 100_000];
    rows[0] = vec!["x"; 100_000];
    assert!(table(&rows).len() < 2_000_000);
}

#[test]
fn a_large_slide_that_is_shown_again_and_again_is_refused() {
    let deck = |times: usize, letters: usize| {
        let ids = "<p:sldId id=\"1\" r:id=\"r1\"/>".repeat(times);
        let words = "x".repeat(letters);
        let part = |name: &str, text: String| (name.to_owned(), text.into_bytes());
        zip_of(&[
            part(
                "ppt/presentation.xml",
                format!("<p:p xmlns:p=\"p\" xmlns:r=\"r\">{ids}</p:p>"),
            ),
            part(
                "ppt/_rels/presentation.xml.rels",
                "<R><R Id=\"r1\" Type=\"x/slide\" Target=\"slides/s1.xml\"/></R>".into(),
            ),
            part(
                "ppt/slides/s1.xml",
                format!("<p><spTree><sp><txBody><p><t>{words}</t></p></txBody></sp></spTree></p>"),
            ),
        ])
    };
    let fine = convert("a.pptx", &deck(3, 5)).unwrap();
    assert_eq!(fine.markdown.matches("xxxxx").count(), 3);
    let bad = convert("a.pptx", &deck(1000, 1 << 20));
    assert_eq!(bad.unwrap_err(), FAR_LARGER);
}

#[test]
fn the_limits_of_a_zip_count_for_the_zips_in_it() {
    let text = |n: usize| (format!("{n}.txt"), vec![b' '; 60 << 20]);
    let inner = zip_of(&(0..5).map(text).collect::<Vec<_>>());
    let two = [("a.zip".to_owned(), inner.clone()), ("b.zip".into(), inner)];
    assert_eq!(convert("all.zip", &zip_of(&two)).unwrap_err(), TOO_LARGE);

    let small = |n: usize| (format!("{n}.txt"), b"word".to_vec());
    let inner = zip_of(&(0..3000).map(small).collect::<Vec<_>>());
    let two = [("a.zip".to_owned(), inner.clone()), ("b.zip".into(), inner)];
    let c = convert("all.zip", &zip_of(&two)).unwrap();
    assert!(
        c.markdown
            .contains("Only the first 5000 files of the ZIP are here.")
    );
    assert_eq!(c.markdown.matches("word").count(), 5000 - 2);
}
