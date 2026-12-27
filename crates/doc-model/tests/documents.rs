use doc_model::layout::{ImageSpace, layout, toggle_details};
use doc_model::{Block, Document, LayoutOptions, TargetKind};

const SAMPLE: &str = r##"{
  "title": "Vec\u001b]0;pwned\u0007", "url": "https://x.test/a",
  "blocks": [
    {"type":"heading","level":1,"id":"top","content":[{"type":"text","text":"Struct "},{"type":"code","text":"Vec"}]},
    {"type":"paragraph","content":[
      {"type":"text","text":"A contiguous growable array, "},
      {"type":"text","text":"written ","bold":true},
      {"type":"link","href":"https://x.test/b(c)","el":3,"content":[{"type":"code","text":"Vec<T>"}]},
      {"type":"text","text":" and more."}]},
    {"type":"callout","kind":"warning","blocks":[{"type":"paragraph","content":[{"type":"text","text":"Careful."}]}]},
    {"type":"list","ordered":true,"start":9,"items":[
      {"blocks":[{"type":"paragraph","content":[{"type":"text","text":"nine"}]}]},
      {"blocks":[{"type":"paragraph","content":[{"type":"text","text":"ten"}]},
        {"type":"list","items":[{"blocks":[{"type":"details","summary":[{"type":"text","text":"More"}],
          "blocks":[{"type":"paragraph","content":[{"type":"text","text":"secret"}]}]}]}]}]}]},
    {"type":"table","header":[{"content":[{"type":"text","text":"Name"}]},{"content":[{"type":"text","text":"Meaning"}],"align":"right"}],
      "rows":[[{"content":[{"type":"code","text":"a|b"}]},{"content":[{"type":"text","text":"either one of them"}]}],
              [{"content":[{"type":"text","text":"日本語"}]},{"content":[{"type":"link","href":"#top","content":[{"type":"text","text":"up"}]}]}]]},
    {"type":"code","lang":"rust","text":"fn main() {\n\tlet  x = \"```\";   \n\n}\n"},
    {"type":"image","alt":"diagram","src":"https://x.test/d.svg","width":400,"height":200,"el":7},
    {"type":"rule"}
  ]}"##;

fn sample() -> Document {
    Document::from_json(SAMPLE).unwrap()
}

#[test]
fn escape_sequences_never_reach_any_output() {
    let hostile = SAMPLE.replace("Careful.", r"\u001b]52;c;ZXZpbA==\u0007\u009b2J\u202e");
    let hostile = hostile.replace("either one", r"\u001b[H\u001bPq").replace("fn main", r"\u001b_G\u0008fn main");
    let doc = Document::from_json(&hostile).unwrap();
    let codes: String = layout(&doc, &LayoutOptions::default()).codes.iter().map(|c| c.text.clone()).collect();
    for output in [doc.to_markdown(), doc.to_text(60, false), doc.to_json(), doc.title.to_string(), codes] {
        assert!(!output.chars().any(|c| c.is_control() && c != '\n' && c != '\t'), "{output:?}");
        assert!(!output.contains('\u{202e}'));
    }
}

#[test]
fn code_source_is_exact() {
    let layout = layout(&sample(), &LayoutOptions { width: 20, ..Default::default() });
    assert_eq!(layout.codes[0].text, "fn main() {\n\tlet  x = \"```\";   \n\n}");
}

#[test]
fn rows_never_exceed_the_width() {
    let mut doc = sample();
    for width in 1..=100 {
        for ascii in [false, true] {
            let options = LayoutOptions { width, ascii, ..Default::default() };
            for line in layout(&doc, &options).lines {
                // A two-cell character cannot be split into a one-cell row.
                assert!(line.width() <= width.max(2), "{width}: {:?}", line.text());
            }
        }
    }
    doc.blocks = vec![Block::Rule];
    assert_eq!(layout(&doc, &LayoutOptions { width: 5, ..Default::default() }).lines[0].text(), "─────");
}

#[test]
fn ascii_mode_uses_only_ascii_chrome() {
    let json = SAMPLE.replace("日本語", "nihongo");
    let text = Document::from_json(&json).unwrap().to_text(60, true);
    assert!(text.is_ascii(), "{text}");
}

#[test]
fn table_is_aligned() {
    let text = sample().to_text(60, false);
    let table: Vec<&str> = text.lines().filter(|l| l.starts_with(['┌', '│', '├', '└']) && !l.contains("fn")).collect();
    assert_eq!(table[0], "┌────────┬────────────────────┐");
    assert_eq!(table[1], "│ Name   │            Meaning │");
    assert_eq!(table[3], "│ `a|b`  │ either one of them │");
    assert_eq!(table[4], "│ 日本語 │ up                 │");
}

#[test]
fn wide_tables_stack_in_narrow_panes() {
    let text = sample().to_text(18, false);
    assert!(text.contains("Name: `a|b`"), "{text}");
}

#[test]
fn details_toggle_through_nested_lists() {
    let mut doc = sample();
    let options = LayoutOptions::default();
    let before = layout(&doc, &options);
    let path = before
        .targets
        .iter()
        .find_map(|t| match &t.kind {
            TargetKind::Details { path } => Some(path.clone()),
            _ => None,
        })
        .unwrap();
    assert!(!doc.to_text(80, false).contains("secret"));
    assert!(toggle_details(&mut doc.blocks, &path));
    assert!(doc.to_text(80, false).contains("secret"));
    assert!(!toggle_details(&mut doc.blocks, &[99, 0]));
}

#[test]
fn targets_point_at_the_row_that_shows_them() {
    for width in [20, 40, 80] {
        let layout = layout(&sample(), &LayoutOptions { width, ..Default::default() });
        for (i, target) in layout.targets.iter().enumerate() {
            let shown = layout.lines[target.line].spans.iter().any(|s| s.target == Some(i));
            assert!(shown, "width {width}: {target:?}");
        }
    }
}

#[test]
fn images_reserve_rows_that_keep_the_aspect_ratio() {
    let images = Some(ImageSpace { cell_width: 10.0, cell_height: 20.0, max_rows: 30 });
    let layout = layout(&sample(), &LayoutOptions { images, ..Default::default() });
    let slot = &layout.images[0];
    assert_eq!((slot.columns, slot.rows), (40, 10));
    assert!(layout.lines[slot.line..slot.line + slot.rows].iter().all(|l| l.spans.is_empty()));
}

#[test]
fn markdown() {
    let md = sample().to_markdown();
    assert!(
        md.starts_with(
            "# Struct `Vec`\n\nA contiguous growable array, **written** [`Vec<T>`](https://x.test/b%28c%29) and more.\n"
        ),
        "{md}"
    );
    assert!(md.contains("> **WARNING**\n>\n> Careful."), "{md}");
    assert!(md.contains("9. nine\n10. ten\n    - **More**"), "{md}");
    assert!(md.contains("| `a\\|b` | either one of them |"), "{md}");
    // The snippet contains three backticks, so the fence needs four.
    assert!(md.contains("````rust\nfn main() {\n\tlet  x = \"```\";   \n\n}\n````"), "{md}");
}

#[test]
fn json_round_trips_without_live_element_handles() {
    let json = sample().to_json();
    assert!(!json.contains("\"el\""));
    let again = Document::from_json(&json).unwrap();
    assert_eq!(again.to_markdown(), sample().to_markdown());
}

#[test]
fn a_picture_is_set_apart_from_what_follows() {
    let json = r#"{"blocks":[{"type":"image","alt":"a","width":100,"height":40,"el":1},
        {"type":"paragraph","content":[{"type":"text","text":"after"}]}]}"#;
    let images = Some(ImageSpace { cell_width: 10.0, cell_height: 20.0, max_rows: 30 });
    let layout = layout(&Document::from_json(json).unwrap(), &LayoutOptions { images, ..Default::default() });
    let rows: Vec<String> = layout.lines.iter().map(|l| l.text()).collect();
    assert_eq!(rows, ["", "", "", "after"]);
}
