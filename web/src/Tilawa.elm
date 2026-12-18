module Tilawa exposing
    ( Candidate
    , Check(..)
    , Correction(..)
    , Event(..)
    , Length(..)
    , Lock(..)
    , Madd
    , Mistake(..)
    , Slip(..)
    , Verdict
    , correction
    , eventDecoder
    , names
    , slip
    )

{-| Tilawa's session events, decoded at the boundary.
-}

import Book exposing (Location, locationDecoder)
import Json.Decode as D exposing (Decoder)


type Lock
    = Locked
    | Ambiguous
    | Searching


type Check
    = Confirmed
    | Suspected
      -- The reciter corrected themselves, or went back for a skipped passage.
    | Resolved
    | Uncertain


{-| How a mistake appears on the page while words are hidden.
-}
type Slip
    = -- A different word was said. Its slot turns red without revealing it.
      Wrong
      -- Words were left out. Their slots are outlined, still hidden.
    | Missing
      -- Something was said between two words.
    | Extra
      -- The right word, pronounced imperfectly. It is shown with an underline.
    | Sound


type Mistake
    = WrongWord
    | OmittedWord
    | AddedWord
    | SkippedPassage
    | ShortVowel
    | LongVowel
    | VowelLength
    | ConsonantHHa
    | ConsonantAinHamza
    | ConsonantSadSin
    | ConsonantDadDal
    | ConsonantTaTa
    | ConsonantQafKaf
    | ConsonantDhalZay
    | ConsonantThaSin
    | ConsonantZhaDhal
    | ConsonantKhaHa
    | ConsonantShinSin
    | MissingShadda
    | MaddNatural
    | Tafkheem
    | Ghunna
    | Qalqalah
    | OtherMistake


type Length
    = Short
    | Long


type alias Madd =
    { held : Float, min : Int, max : Int, direction : Length }


type Correction
    = Measured Madd
    | Flagged Mistake


type alias Verdict =
    { id : String
    , state : Check
    , location : Location
    , reason : Mistake
    , confidence : Float
    , madd : Maybe Madd
    , due : Bool
    }


type alias Candidate =
    { word : Location, spanStart : Location }


type Event
    = Loading
    | Starting
    | Listening
    | Level Float
    | Finished
    | Failed
    | Denied
    | Position { audioMs : Float, state : Lock, observed : List Candidate, withdrawn : List Location }
    | Checker Verdict
    | Other


mistakeSlip : Mistake -> Slip
mistakeSlip mistake =
    case mistake of
        WrongWord ->
            Wrong

        OmittedWord ->
            Missing

        SkippedPassage ->
            Missing

        AddedWord ->
            Extra

        ShortVowel ->
            Sound

        LongVowel ->
            Sound

        VowelLength ->
            Sound

        ConsonantHHa ->
            Sound

        ConsonantAinHamza ->
            Sound

        ConsonantSadSin ->
            Sound

        ConsonantDadDal ->
            Sound

        ConsonantTaTa ->
            Sound

        ConsonantQafKaf ->
            Sound

        ConsonantDhalZay ->
            Sound

        ConsonantThaSin ->
            Sound

        ConsonantZhaDhal ->
            Sound

        ConsonantKhaHa ->
            Sound

        ConsonantShinSin ->
            Sound

        MissingShadda ->
            Sound

        MaddNatural ->
            Sound

        Tafkheem ->
            Sound

        Ghunna ->
            Sound

        Qalqalah ->
            Sound

        OtherMistake ->
            Sound


slip : Correction -> Slip
slip c =
    case c of
        Flagged mistake ->
            mistakeSlip mistake

        Measured _ ->
            Sound


mistakeNames : Mistake -> ( String, String )
mistakeNames mistake =
    case mistake of
        WrongWord ->
            ( "Wrong word", "كلمة خاطئة" )

        OmittedWord ->
            ( "Omitted word", "كلمة ناقصة" )

        AddedWord ->
            ( "Added word", "كلمة زائدة" )

        SkippedPassage ->
            ( "Skipped passage", "مقطع متروك" )

        ShortVowel ->
            ( "Short vowel", "حركة قصيرة" )

        LongVowel ->
            ( "Long vowel", "حرف مد" )

        VowelLength ->
            ( "Vowel length", "طول الحركة" )

        ConsonantHHa ->
            ( "h / ha", "الهاء والحاء" )

        ConsonantAinHamza ->
            ( "ain / hamza", "العين والهمزة" )

        ConsonantSadSin ->
            ( "sad / sin", "الصاد والسين" )

        ConsonantDadDal ->
            ( "dad / dal", "الضاد والدال" )

        ConsonantTaTa ->
            ( "ta / ta", "الطاء والتاء" )

        ConsonantQafKaf ->
            ( "qaf / kaf", "القاف والكاف" )

        ConsonantDhalZay ->
            ( "dhal / zay", "الذال والزاي" )

        ConsonantThaSin ->
            ( "tha / sin", "الثاء والسين" )

        ConsonantZhaDhal ->
            ( "zha / dhal", "الظاء والذال" )

        ConsonantKhaHa ->
            ( "kha / ha", "الخاء والحاء" )

        ConsonantShinSin ->
            ( "shin / sin", "الشين والسين" )

        MissingShadda ->
            ( "Double the consonant", "شدّد الحرف" )

        MaddNatural ->
            ( "Check the madd", "راجع المدّ" )

        Tafkheem ->
            ( "Tafkheem", "التفخيم" )

        Ghunna ->
            ( "Ghunna", "الغنّة" )

        Qalqalah ->
            ( "Qalqalah", "القلقلة" )

        OtherMistake ->
            ( "Check word", "راجع الكلمة" )


names : Correction -> ( String, String )
names c =
    case c of
        Flagged mistake ->
            mistakeNames mistake

        Measured madd ->
            case madd.direction of
                Short ->
                    ( "Hold longer", "أطِل المدّ" )

                Long ->
                    ( "Shorten the madd", "قصّر المدّ" )


correction : Verdict -> Correction
correction verdict =
    case ( verdict.reason, verdict.madd ) of
        ( MaddNatural, Just counts ) ->
            Measured counts

        ( reason, _ ) ->
            Flagged reason



-- DECODERS


mistakeDecoder : Decoder Mistake
mistakeDecoder =
    D.string
        |> D.map
            (\name ->
                case name of
                    "wrong_word" ->
                        WrongWord

                    "omitted_word" ->
                        OmittedWord

                    "added_word" ->
                        AddedWord

                    "skipped_passage" ->
                        SkippedPassage

                    "short_vowel" ->
                        ShortVowel

                    "long_vowel" ->
                        LongVowel

                    "vowel_length" ->
                        VowelLength

                    "consonant_h_ha" ->
                        ConsonantHHa

                    "consonant_ain_hamza" ->
                        ConsonantAinHamza

                    "consonant_sad_sin" ->
                        ConsonantSadSin

                    "consonant_dad_dal" ->
                        ConsonantDadDal

                    "consonant_ta_ta" ->
                        ConsonantTaTa

                    "consonant_qaf_kaf" ->
                        ConsonantQafKaf

                    "consonant_dhal_zay" ->
                        ConsonantDhalZay

                    "consonant_tha_sin" ->
                        ConsonantThaSin

                    "consonant_zha_dhal" ->
                        ConsonantZhaDhal

                    "consonant_kha_ha" ->
                        ConsonantKhaHa

                    "consonant_shin_sin" ->
                        ConsonantShinSin

                    "missing_shadda" ->
                        MissingShadda

                    "madd_natural" ->
                        MaddNatural

                    "tafkheem" ->
                        Tafkheem

                    "ghunna" ->
                        Ghunna

                    "qalqalah" ->
                        Qalqalah

                    _ ->
                        OtherMistake
            )


checkDecoder : Decoder Check
checkDecoder =
    D.string
        |> D.map
            (\state ->
                case state of
                    "confirmed" ->
                        Confirmed

                    "suspected" ->
                        Suspected

                    "resolved" ->
                        Resolved

                    _ ->
                        Uncertain
            )


lockDecoder : Decoder Lock
lockDecoder =
    D.string
        |> D.map
            (\state ->
                case state of
                    "locked" ->
                        Locked

                    "ambiguous" ->
                        Ambiguous

                    _ ->
                        Searching
            )


lengthDecoder : Decoder Length
lengthDecoder =
    D.string
        |> D.andThen
            (\direction ->
                case direction of
                    "short" ->
                        D.succeed Short

                    "long" ->
                        D.succeed Long

                    _ ->
                        D.fail ("Unknown madd direction " ++ direction)
            )


maddDecoder : Decoder Madd
maddDecoder =
    D.map4 Madd
        (D.field "held" D.float)
        (D.at [ "expected", "min" ] D.int)
        (D.at [ "expected", "max" ] D.int)
        (D.field "direction" lengthDecoder)


verdictDecoder : Decoder Verdict
verdictDecoder =
    D.map7 Verdict
        (D.field "id" D.string)
        (D.field "state" checkDecoder)
        (D.field "location" locationDecoder)
        (D.field "errorClass" mistakeDecoder)
        (D.field "confidence" D.float)
        (D.maybe (D.field "madd" maddDecoder))
        (D.maybe (D.field "due" D.bool) |> D.map (Maybe.withDefault False))


candidateDecoder : Decoder Candidate
candidateDecoder =
    D.map2 Candidate
        (D.field "word" locationDecoder)
        (D.at [ "span", "start" ] locationDecoder)


positionDecoder : Decoder Event
positionDecoder =
    D.map4
        (\audioMs state observed withdrawn ->
            Position { audioMs = audioMs, state = state, observed = observed, withdrawn = withdrawn }
        )
        (D.field "timeMs" D.float)
        (D.field "state" lockDecoder)
        (D.field "observed" (D.list candidateDecoder))
        (D.maybe (D.field "withdrawn" (D.list locationDecoder)) |> D.map (Maybe.withDefault []))


eventDecoder : Decoder Event
eventDecoder =
    D.field "type" D.string
        |> D.andThen
            (\kind ->
                case kind of
                    "loading" ->
                        D.succeed Loading

                    "starting" ->
                        D.succeed Starting

                    "listening" ->
                        D.succeed Listening

                    "level" ->
                        D.map Level (D.field "rms" D.float)

                    "finished" ->
                        D.succeed Finished

                    "failed" ->
                        D.succeed Failed

                    "denied" ->
                        D.succeed Denied

                    "position" ->
                        positionDecoder

                    "checker" ->
                        D.map Checker verdictDecoder

                    _ ->
                        D.succeed Other
            )
