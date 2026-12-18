//! Tilawa's session events, decoded at the boundary.
use book::Location;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct Span {
    pub start: Location,
    pub end: Location,
}
#[derive(Deserialize)]
pub struct Candidate {
    /// The word the reciter is in. Tilawa reports it from its first sound or two.
    pub word: Location,
    pub span: Span,
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lock {
    Locked,
    Ambiguous,
    #[serde(other)]
    Searching,
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Check {
    Confirmed,
    Suspected,
    /// The reciter corrected themselves, or went back for a skipped passage.
    Resolved,
    #[serde(other)]
    Uncertain,
}

/// How a mistake appears on the page while words are hidden.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Slip {
    /// A different word was said. Its slot turns red without revealing it.
    Wrong,
    /// Words were left out. Their slots are outlined, still hidden.
    Missing,
    /// Something was said between two words.
    Extra,
    /// The right word, pronounced imperfectly. It is shown with an underline.
    Sound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mistake {
    WrongWord,
    OmittedWord,
    AddedWord,
    SkippedPassage,
    ShortVowel,
    LongVowel,
    VowelLength,
    ConsonantHHa,
    ConsonantAinHamza,
    ConsonantSadSin,
    ConsonantDadDal,
    ConsonantTaTa,
    ConsonantQafKaf,
    ConsonantDhalZay,
    ConsonantThaSin,
    ConsonantZhaDhal,
    ConsonantKhaHa,
    ConsonantShinSin,
    MissingShadda,
    MaddNatural,
    Tafkheem,
    Ghunna,
    Qalqalah,
    #[serde(other)]
    Other,
}

impl Mistake {
    pub fn slip(self) -> Slip {
        match self {
            Self::WrongWord => Slip::Wrong,
            Self::OmittedWord | Self::SkippedPassage => Slip::Missing,
            Self::AddedWord => Slip::Extra,
            Self::ShortVowel
            | Self::LongVowel
            | Self::VowelLength
            | Self::ConsonantHHa
            | Self::ConsonantAinHamza
            | Self::ConsonantSadSin
            | Self::ConsonantDadDal
            | Self::ConsonantTaTa
            | Self::ConsonantQafKaf
            | Self::ConsonantDhalZay
            | Self::ConsonantThaSin
            | Self::ConsonantZhaDhal
            | Self::ConsonantKhaHa
            | Self::ConsonantShinSin
            | Self::MissingShadda
            | Self::MaddNatural
            | Self::Tafkheem
            | Self::Ghunna
            | Self::Qalqalah
            | Self::Other => Slip::Sound,
        }
    }
    pub fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::WrongWord => ("Wrong word", "كلمة خاطئة"),
            Self::OmittedWord => ("Omitted word", "كلمة ناقصة"),
            Self::AddedWord => ("Added word", "كلمة زائدة"),
            Self::SkippedPassage => ("Skipped passage", "مقطع متروك"),
            Self::ShortVowel => ("Short vowel", "حركة قصيرة"),
            Self::LongVowel => ("Long vowel", "حرف مد"),
            Self::VowelLength => ("Vowel length", "طول الحركة"),
            Self::ConsonantHHa => ("h / ha", "الهاء والحاء"),
            Self::ConsonantAinHamza => ("ain / hamza", "العين والهمزة"),
            Self::ConsonantSadSin => ("sad / sin", "الصاد والسين"),
            Self::ConsonantDadDal => ("dad / dal", "الضاد والدال"),
            Self::ConsonantTaTa => ("ta / ta", "الطاء والتاء"),
            Self::ConsonantQafKaf => ("qaf / kaf", "القاف والكاف"),
            Self::ConsonantDhalZay => ("dhal / zay", "الذال والزاي"),
            Self::ConsonantThaSin => ("tha / sin", "الثاء والسين"),
            Self::ConsonantZhaDhal => ("zha / dhal", "الظاء والذال"),
            Self::ConsonantKhaHa => ("kha / ha", "الخاء والحاء"),
            Self::ConsonantShinSin => ("shin / sin", "الشين والسين"),
            Self::MissingShadda => ("Double the consonant", "شدّد الحرف"),
            Self::MaddNatural => ("Check the madd", "راجع المدّ"),
            Self::Tafkheem => ("Tafkheem", "التفخيم"),
            Self::Ghunna => ("Ghunna", "الغنّة"),
            Self::Qalqalah => ("Qalqalah", "القلقلة"),
            Self::Other => ("Check word", "راجع الكلمة"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Deserialize)]
pub struct Counts {
    pub min: u8,
    pub max: u8,
}

#[derive(Clone, Copy, PartialEq, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Length {
    Short,
    Long,
}

#[derive(Clone, Copy, PartialEq, Debug, Deserialize)]
pub struct Madd {
    pub held: f32,
    pub expected: Counts,
    pub direction: Length,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Correction {
    Measured(Madd),
    Check(Mistake),
}

impl Correction {
    pub fn slip(self) -> Slip {
        match self {
            Self::Check(reason) => reason.slip(),
            Self::Measured(_) => Slip::Sound,
        }
    }
    pub fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Check(reason) => reason.names(),
            Self::Measured(madd) => match madd.direction {
                Length::Short => ("Hold longer", "أطِل المدّ"),
                Length::Long => ("Shorten the madd", "قصّر المدّ"),
            },
        }
    }
}

/// One checker decision about one word.
#[derive(Deserialize)]
pub struct Verdict {
    pub id: String,
    pub state: Check,
    pub location: Location,
    #[serde(rename = "errorClass")]
    pub reason: Mistake,
    pub confidence: f32,
    pub madd: Option<Madd>,
    #[serde(default)]
    pub due: bool,
}

impl Verdict {
    pub fn correction(&self) -> Correction {
        match (self.reason, self.madd) {
            (Mistake::MaddNatural, Some(counts)) => Correction::Measured(counts),
            (reason, _) => Correction::Check(reason),
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Event {
    Loading,
    Starting,
    Listening,
    Level {
        rms: f32,
    },
    Finished,
    Failed,
    Denied,
    Position {
        #[serde(rename = "timeMs")]
        audio_ms: u64,
        state: Lock,
        observed: Vec<Candidate>,
        #[serde(default)]
        withdrawn: Vec<Location>,
    },
    Checker(Verdict),
    #[serde(other)]
    Other,
}
