use super::*;
use rune::{AnimExt, Curve, Drag, Easing, Transition};

#[derive(Default)]
pub(super) enum Swipe {
    #[default]
    Idle,
    Dragging {
        dx: f32,
        next: Box<Sheet>,
    },
    Returning(Box<Sheet>),
    Turning(Box<Sheet>),
}

#[derive(PartialEq, Eq)]
pub(super) enum Gesture {
    Tap,
    Handled,
}

fn neighbor(page: Page, dx: f32, dy: f32) -> Option<Page> {
    if dx.abs() <= dy.abs() {
        return None;
    }
    let target = if dx > 0. { page.0 + 1 } else { page.0 - 1 };
    (1..=604).contains(&target).then_some(Page(target))
}

impl Reader {
    pub(super) fn replace_sheet(&mut self, page: Page, verse: Option<Verse>) -> Result<()> {
        // Reuse the exact preview under the finger, keeping the departing sheet
        // only until the slide ends. Other navigation replaces the sheet outright.
        if let Swipe::Dragging { next, .. } = std::mem::take(&mut self.swipe)
            && next.number == page
            && verse.is_none()
        {
            let previous = std::mem::replace(&mut self.page, *next);
            self.swipe = Swipe::Turning(Box::new(previous));
        } else {
            self.page = self.load_sheet(page, verse)?;
        }
        Ok(())
    }

    /// A page as the reader left it, with its kept selection and practice. A
    /// verse to start at opens it fresh.
    fn load_sheet(&self, page: Page, verse: Option<Verse>) -> Result<Sheet> {
        let kept = verse.is_none().then(|| self.sessions.get(&page)).flatten();
        let mut sheet = Sheet::load(
            self.host.as_ref(),
            &self.glyphs,
            &self.decor,
            page,
            verse.or(kept.map(|kept| kept.start)),
            self.display,
        )?;
        if let Some(kept) = kept {
            sheet.paint(&kept.progress, self.display)?;
        }
        Ok(sheet)
    }

    pub(super) fn page_gesture(&mut self, drag: &Drag, tx: &mut Tx) -> Gesture {
        if matches!(self.take, Take::Finishing(_)) {
            return Gesture::Handled;
        }
        let target = neighbor(self.page.number, drag.dx, drag.dy);
        // Rune snaps drag moves by default, including a release batched in
        // the same frame. Only the settling track opts into motion below.
        tx.animated();
        match drag.phase {
            Phase::Down => self.swipe = Swipe::Idle,
            Phase::Move => {
                if let Some(page) = target {
                    let dx = drag.dx.clamp(-drag.w, drag.w);
                    if let Swipe::Dragging { dx: offset, next } = &mut self.swipe
                        && next.number == page
                    {
                        *offset = dx;
                    } else if drag.dx.abs() >= 6. {
                        self.swipe = self.preview(page, dx);
                    }
                } else {
                    self.swipe = Swipe::Idle;
                }
            }
            Phase::Up => {
                if let Some(page) = target.filter(|_| !drag.cancelled && drag.dx.abs() >= 32.) {
                    self.turn(page);
                } else if let Swipe::Dragging { next, .. } = std::mem::take(&mut self.swipe) {
                    self.swipe = Swipe::Returning(next);
                } else if !drag.cancelled && drag.dx.abs() < 10. && drag.dy.abs() < 10. {
                    return Gesture::Tap;
                }
            }
        }
        Gesture::Handled
    }

    fn preview(&self, page: Page, dx: f32) -> Swipe {
        match self.load_sheet(page, None) {
            Ok(next) => Swipe::Dragging {
                dx,
                next: Box::new(next),
            },
            Err(_) => Swipe::Idle,
        }
    }
}

impl Swipe {
    pub(super) fn track(&self, s: &Reader, width: f32, height: f32, style: PageStyle) -> El {
        let current = &s.page;
        // One translated strip keeps the two page edges together even on slow frames.
        // The stationary parent owns gestures so offsets never feed back into hit tests.
        let panel = |page: &Sheet, x| {
            el().key(format!("sheet-{}", page.number.0))
                .absolute(x, 0.)
                .size(width, height)
                .center()
                .child(sheet(s, page, style, width, height))
        };
        let direction = |other: &Sheet| {
            if other.number.0 > current.number.0 {
                -width
            } else {
                width
            }
        };
        let strip = el().size(width, height).instant_changes();
        let (x, pages) = match self {
            Self::Idle => (0., strip.child(panel(current, 0.))),
            Self::Dragging { dx, next } => (
                *dx,
                strip
                    .child(panel(current, 0.))
                    .child(panel(next, direction(next))),
            ),
            Self::Returning(next) => (
                0.,
                strip
                    .child(panel(current, 0.))
                    .child(panel(next, direction(next))),
            ),
            Self::Turning(previous) => {
                let end = direction(previous);
                (
                    end,
                    strip.child(panel(previous, 0.)).child(panel(current, -end)),
                )
            }
        };
        let track = el()
            .key("page-track")
            .size(width, height)
            .transition(Transition::none())
            .offset(x, 0.)
            .child(pages);
        // Keep direct dragging instant. A turn travels farther than a short
        // return, so give it more time and ease gently into the final position.
        let motion = match self {
            Self::Turning(_) => Curve::tween(0.38, Easing::cubic(0.28, 0.36, 0.34, 1.)),
            Self::Returning(_) => Curve::tween(0.28, Easing::EASE_OUT),
            Self::Idle | Self::Dragging { .. } => return track,
        };
        track
            .animated_changes()
            .offset_motion(motion.completion(1))
            .on_anim_complete(|s: &mut Reader, _, finished, tx| {
                if finished && matches!(s.swipe, Swipe::Returning(_) | Swipe::Turning(_)) {
                    tx.instant();
                    s.swipe = Swipe::Idle;
                }
            })
    }
}
