use gpui::{IntoElement, PathBuilder, Styled, canvas, point, px, rgb};

pub fn pin(pinned: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let at = |x, y| bounds.origin + point(px(x), px(y));
            let color = rgb(if pinned { 0xffce81 } else { 0xa3afc1 });
            let mut head = if pinned {
                PathBuilder::fill()
            } else {
                PathBuilder::stroke(px(1.4))
            };
            head.move_to(at(4.5, 2.5));
            for (x, y) in [
                (11.5, 2.5),
                (10.5, 4.5),
                (10.5, 7.0),
                (12.5, 9.0),
                (12.5, 10.5),
                (3.5, 10.5),
                (3.5, 9.0),
                (5.5, 7.0),
                (5.5, 4.5),
            ] {
                head.line_to(at(x, y));
            }
            head.close();
            if let Ok(path) = head.build() {
                window.paint_path(path, color);
            }

            let mut needle = PathBuilder::stroke(px(1.4));
            needle.move_to(at(8.0, 10.5));
            needle.line_to(at(8.0, 14.5));
            if let Ok(path) = needle.build() {
                window.paint_path(path, color);
            }
        },
    )
    .size(px(16.))
}
