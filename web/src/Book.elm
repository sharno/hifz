module Book exposing
    ( Chapter
    , Key
    , Location
    , Section
    , chapterDecoder
    , key
    , locationDecoder
    , sectionDecoder
    , startsJuz
    )

{-| The Mushaf's index data, decoded once at the boundary.
-}

import Json.Decode as D exposing (Decoder)


type alias Location =
    { surah : Int, ayah : Int, word : Int }


{-| Reading order. Sets and dictionaries key words by it.
-}
type alias Key =
    ( Int, Int, Int )


key : Location -> Key
key { surah, ayah, word } =
    ( surah, ayah, word )


locationDecoder : Decoder Location
locationDecoder =
    D.map3 Location
        (D.field "surah" D.int)
        (D.field "ayah" D.int)
        (D.field "word" D.int)


type alias Chapter =
    { number : Int, page : Int, arabic : String, name : String }


chapterDecoder : Decoder Chapter
chapterDecoder =
    D.map4 Chapter
        (D.field "number" D.int)
        (D.field "page" D.int)
        (D.field "arabic" D.string)
        (D.field "name" D.string)


type alias Section =
    { surah : Int
    , ayah : Int
    , page : Int
    , opening : String
    , juz : Int
    , rub : Maybe Int
    }


sectionDecoder : Decoder Section
sectionDecoder =
    D.map6 Section
        (D.at [ "start", "surah" ] D.int)
        (D.at [ "start", "ayah" ] D.int)
        (D.field "page" D.int)
        (D.field "opening" D.string)
        (D.field "juz" D.int)
        (D.field "rub" (D.nullable D.int))


startsJuz : Section -> Bool
startsJuz section =
    case section.rub of
        Just rub ->
            modBy 8 rub == 1

        Nothing ->
            False
