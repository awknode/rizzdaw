#![forbid(unsafe_code)]

use rune::{AppSpec, Cx, El, col, text, tok};

fn view(_: &(), _: &mut Cx<()>) -> El {
    let theme = tok::theme(true);
    col()
        .w_full()
        .h_full()
        .center()
        .fill(theme.bg)
        .child(text("RizzDAW").font(tok::type_::TITLE).color(theme.text))
}

fn main() {
    rune::run(AppSpec::new("RizzDAW · Rune", (480.0, 270.0), || (), view));
}
