//! The one-line status above the toolbar, and the states it reports.
use super::*;

impl Reader {
    pub(super) fn visible_correction(&self) -> Option<(book::Location, Correction)> {
        match self.take {
            Take::Listening(_, Tracking::Update(Place::Following, _), _) | Take::Review => self
                .progress
                .marks
                .values()
                .min_by_key(|(at, _)| *at)
                .copied(),
            Take::Listening(
                _,
                Tracking::Waiting
                | Tracking::Update(Place::Finding | Place::Ambiguous | Place::Elsewhere(_), _),
                _,
            )
            | Take::Ready
            | Take::Preparing
            | Take::Loading
            | Take::Finishing(_)
            | Take::Denied
            | Take::Failed => None,
        }
    }

    /// Tilawa is following, and the reciter has been silent for a while.
    pub(super) fn stuck(&self) -> bool {
        matches!(
            self.take,
            Take::Listening(_, Tracking::Update(Place::Following, _), Meter::Silent)
        ) && self
            .progress
            .remaining(&self.page.selection)
            .next()
            .is_some()
    }

    /// Where to restart after a take with wrong or missing words.
    pub(super) fn retry(&self) -> Option<book::Location> {
        if self.take != Take::Review {
            return None;
        }
        let (at, _) = self
            .progress
            .marks
            .values()
            .filter(|(_, c)| matches!(c.slip(), Slip::Wrong | Slip::Missing))
            .min_by_key(|(at, _)| *at)?;
        Some(book::Location { word: 1, ..*at })
    }

    pub(super) fn status(&self) -> (String, String, u32) {
        let (en, ar, ink) = match self.take {
            Take::Preparing => ("Starting microphone…", "جارٍ تشغيل الميكروفون…", MUTED),
            Take::Loading => ("Loading models…", "جارٍ تحميل نماذج التلاوة…", MUTED),
            Take::Listening(_, Tracking::Waiting, _) => {
                let ayah = self.page.selection.first;
                return (
                    format!("Listening · Start at ayah {ayah}"),
                    format!("أستمع إليك · ابدأ من الآية {ayah}"),
                    PINE,
                );
            }
            Take::Listening(_, Tracking::Update(Place::Finding, _), _) => (
                "Listening · Finding your place",
                "أستمع إليك · جارٍ تحديد موضعك",
                MUTED,
            ),
            Take::Listening(_, Tracking::Update(Place::Ambiguous, _), _) => {
                ("Several possible matches", "أكثر من موضع محتمل", MUTED)
            }
            Take::Listening(_, Tracking::Update(Place::Elsewhere(at), _), _) => {
                if let Some(chapter) = self.chapter(at.surah) {
                    return (
                        format!("Matched {} · Ayah {}", chapter.name, at.ayah),
                        format!("تطابق مع {} · آية {}", chapter.arabic, at.ayah),
                        0x945315,
                    );
                }
                ("Outside this passage", "خارج المقطع المحدّد", MUTED)
            }
            Take::Finishing(_) => ("Checking recitation…", "جارٍ مراجعة التلاوة…", MUTED),
            Take::Failed => ("Please try again", "تعذّر الإكمال، حاول مجددًا", RED),
            Take::Denied => ("Allow microphone access", "اسمح باستخدام الميكروفون", RED),
            Take::Ready if self.host.microphone().is_none() => {
                ("Manual practice", "تدريب يدوي", MUTED)
            }
            Take::Ready => match self.display {
                Display::Read => (
                    "Hold a word to start there",
                    "اضغط مطوّلًا على كلمة للبدء منها",
                    MUTED,
                ),
                Display::Recall => {
                    let selection = &self.page.selection;
                    if self.progress == Progress::default() {
                        let ayah = selection.first;
                        return if selection.given(Location {
                            word: 1,
                            ..selection.recall
                        }) {
                            (
                                format!("Start at ayah {ayah}, then continue from memory"),
                                format!("اقرأ أول الآية {ayah} ثم أكمل من حفظك"),
                                PINE,
                            )
                        } else {
                            (
                                format!("Start at ayah {ayah}"),
                                format!("ابدأ من الآية {ayah}"),
                                PINE,
                            )
                        };
                    }
                    if let Some((_, at)) = self.progress.remaining(selection).next() {
                        return (
                            format!("Next · Ayah {}, word {}", at.ayah, at.word),
                            format!("التالي · آية {}، كلمة {}", at.ayah, at.word),
                            PINE,
                        );
                    }
                    ("All words revealed", "ظهرت كل الكلمات", MUTED)
                }
            },
            Take::Listening(_, Tracking::Update(Place::Following, _), _) | Take::Review => {
                if let Some((at, reason)) = self.visible_correction() {
                    if reason == Correction::Check(Mistake::SkippedPassage) {
                        return if self.take == Take::Review {
                            (
                                format!("Skipped ayah {}", at.ayah),
                                format!("تركت الآية {}", at.ayah),
                                RED,
                            )
                        } else {
                            (
                                format!("You skipped ayah {} · Go back to it", at.ayah),
                                format!("تركت الآية {} · ارجع إليها", at.ayah),
                                RED,
                            )
                        };
                    }
                    let (en, ar) = reason.names();
                    return (
                        format!("{en} · Ayah {}, word {}", at.ayah, at.word),
                        format!("{ar} · آية {}، كلمة {}", at.ayah, at.word),
                        RED,
                    );
                }
                if self.stuck() {
                    return (
                        "Stuck? Tap Word for a hint".into(),
                        "توقفت؟ اضغط «كلمة» للتلميح".into(),
                        0x945315,
                    );
                }
                let selection = &self.page.selection;
                let count = self.progress.shown_count(selection);
                let total = selection
                    .words
                    .iter()
                    .filter(|(_, at)| *at >= selection.recall)
                    .count();
                let (en, ar) = if self.take == Take::Review {
                    ("Review", "مراجعة")
                } else {
                    ("Following", "متابعة")
                };
                return (
                    format!("{en} · {count}/{total} words"),
                    format!("{ar} · {count} من {total} كلمة"),
                    PINE,
                );
            }
        };
        (en.into(), ar.into(), ink)
    }
}
