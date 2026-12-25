use crate::webassembly::tests::assert_wasm;

// https://tour.gleam.run/advanced-features/todo/
#[test]
fn tour_todo() {
    assert_wasm!(
        r#"
pub fn main() {
  todo as "I haven't written this code yet!"
}

pub fn todo_without_reason() {
  todo
}
"#
    );
}

// Simplified from https://tour.gleam.run/advanced-features/panic/
// `io.println` is replaced with `echo`.
#[test]
fn tour_panic() {
    assert_wasm!(
        r#"
pub fn main() {
  print_score(10)
  print_score(100_000)
  print_score(-1)
}

pub fn print_score(score: Int) {
  case score {
    score if score > 1000 -> echo "High score!"
    score if score > 0 -> echo "Still working on it"
    _ -> panic as "Scores should never be negative!"
  }
}
"#
    );
}

#[test]
fn messages() {
    assert_wasm!(
        r#"
pub fn main(reason: String) -> Int {
  case reason {
    "" -> panic
    "a" -> todo as message(reason)
    _ -> 1 + panic as { "Failed: " <> reason }
  }
}

fn message(reason: String) -> String {
  reason
}

pub fn empty() -> Int {}
"#
    );
}
