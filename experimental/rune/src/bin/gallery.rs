use rizzdaw_rune::components::{Gallery, gallery};

fn main() {
    rune::run(rune::AppSpec::new(
        "RizzDAW  /  Component lab",
        (1280.0, 720.0),
        Gallery::default,
        gallery,
    ));
}
