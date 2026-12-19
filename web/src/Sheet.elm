module Sheet exposing
    ( Content(..)
    , Ink
    , Line
    , PageData
    , Piece(..)
    , Run
    , Running
    , Sheet
    , Surround(..)
    , Target(..)
    , build
    , lastWord
    , lineSurah
    , pageDataDecoder
    , running
    , select
    , view
    , wordText
    )

{-| One Mushaf page: its measured lines, the current selection, and how
each word looks for the current take. Geometry matches the native painter:
a 1200-unit wide page with fixed line steps.
-}

import Book exposing (Chapter, Location, Section, key)
import Html exposing (Html)
import Html.Attributes
import Json.Decode as D exposing (Decoder)
import Ornaments exposing (Ornaments, PageStyle(..))
import Practice exposing (Display(..), Progress, Selection)
import Set
import Svg exposing (Svg)
import Svg.Attributes as A
import Tilawa exposing (Correction, Slip(..))



-- DATA


{-| Ink bounds per 1px of font size, in font coordinates (y up).
-}
type alias Ink =
    { left : Float, right : Float, top : Float, bottom : Float }


type Piece
    = -- An ayah marker, with its glyph's ink bounds in font units.
      Marker Ink
    | Word Location String


{-| `path` is the outline in font units, y up, from the glyph archive. `advance` is its width per 1px of font size.
-}
type alias Run =
    { path : String, advance : Float, piece : Piece }


type
    Content
    -- The surah, and the text its title ligature is drawn from.
    = Heading Int String Ink
    | Basmala String Ink
    | Text (List Run)


type alias Line =
    Content


type alias PageData =
    { number : Int, em : Float, lines : List Line }


type alias Sheet =
    { data : PageData
    , selection : Selection
    }


inkDecoder : Decoder Ink
inkDecoder =
    D.map4 Ink
        (D.field "left" D.float)
        (D.field "right" D.float)
        (D.field "top" D.float)
        (D.field "bottom" D.float)


runDecoder : Decoder Run
runDecoder =
    D.map3 Run
        (D.field "path" D.string)
        (D.field "advance" D.float)
        (D.oneOf
            [ D.map2 Word (D.field "at" Book.locationDecoder) (D.field "text" D.string)
            , D.map Marker (D.field "ink" inkDecoder)
            ]
        )


lineDecoder : Decoder Line
lineDecoder =
    D.oneOf
        [ D.map3 Heading (D.field "heading" D.int) (D.field "title" D.string) (D.field "ink" inkDecoder)
        , D.map2 Basmala (D.field "basmala" D.string) (D.field "ink" inkDecoder)
        , D.map Text (D.field "runs" (D.list runDecoder))
        ]


pageDataDecoder : Decoder PageData
pageDataDecoder =
    D.map3 PageData
        (D.field "number" D.int)
        (D.field "em" D.float)
        (D.field "lines" (D.list lineDecoder))


runs : Content -> List Run
runs content =
    case content of
        Text list ->
            list

        Heading _ _ _ ->
            []

        Basmala _ _ ->
            []


words : PageData -> List ( Int, Location )
words data =
    data.lines
        |> List.indexedMap
            (\i line ->
                runs line
                    |> List.filterMap
                        (\run ->
                            case run.piece of
                                Word at _ ->
                                    Just ( i, at )

                                Marker _ ->
                                    Nothing
                        )
            )
        |> List.concat


build : PageData -> Maybe { surah : Int, ayah : Int } -> Maybe Sheet
build data preferred =
    Practice.newSelection (words data) preferred
        |> Maybe.map (\selection -> { data = data, selection = selection })


{-| The page's last word, when the selection runs to it.
-}
lastWord : Sheet -> Maybe Location
lastWord sheet =
    words sheet.data
        |> List.reverse
        |> List.head
        |> Maybe.map Tuple.second
        |> Maybe.andThen
            (\at ->
                if Practice.inSelection sheet.selection at then
                    Just at

                else
                    Nothing
            )


select : Location -> Sheet -> Sheet
select at sheet =
    case Practice.selectFrom (words sheet.data) at of
        Just selection ->
            { sheet | selection = selection }

        Nothing ->
            sheet


wordText : Sheet -> Location -> Maybe String
wordText sheet at =
    sheet.data.lines
        |> List.concatMap runs
        |> List.filterMap
            (\run ->
                case run.piece of
                    Word loc text ->
                        if loc == at then
                            Just text

                        else
                            Nothing

                    Marker _ ->
                        Nothing
            )
        |> List.head


{-| What a tap on a line opens: a heading's surah, or the surah its words belong to.
-}
lineSurah : Content -> Maybe ( Int, Bool )
lineSurah content =
    case content of
        Heading surah _ _ ->
            Just ( surah, True )

        Basmala _ _ ->
            Nothing

        Text list ->
            list
                |> List.filterMap
                    (\run ->
                        case run.piece of
                            Word at _ ->
                                Just ( at.surah, False )

                            Marker _ ->
                                Nothing
                    )
                |> List.head



-- GEOMETRY


width : Float
width =
    1200


{-| Harakat and waqf signs can cross the line box. Give them space above and
below without changing the printed line spacing.
-}
bleed : Float
bleed =
    40


center : Float
center =
    600


measure : Float
measure =
    1120


type alias Geometry =
    { step : Float, size : Float, opening : Bool }


geometry : PageData -> Geometry
geometry data =
    let
        step =
            if data.number <= 2 then
                178

            else
                124

        widest =
            data.lines |> List.map (runs >> List.map .advance >> List.sum) |> List.maximum |> Maybe.withDefault 1
    in
    { step = step
    , size = min (measure / max widest 0.001) (step * 0.76)
    , opening = data.number <= 2
    }


{-| Left and right edges of every run, right to left, as on the printed page.
-}
positions : Geometry -> List Run -> List ( Run, Float, Float )
positions g list =
    let
        length =
            List.sum (List.map .advance list) * g.size

        gaps =
            toFloat (max 0 (List.length list - 1))

        space =
            if not g.opening && length > measure * 0.82 && gaps > 0 then
                (measure - length) / gaps

            else
                0

        start =
            center + (length + space * gaps) / 2
    in
    list
        |> List.foldl
            (\run ( right, acc ) ->
                let
                    left =
                        right - run.advance * g.size
                in
                ( left - space, ( run, left, right ) :: acc )
            )
            ( start, [] )
        |> Tuple.second
        |> List.reverse



-- LOOKS


type Style
    = MarkerStyle
    | Hidden
    | OutsideHidden
    | Plain
    | Outside
      -- A read-in word before a restart inside its ayah.
    | Given
      -- A wrong word, hidden until tapped.
    | WrongSlot
      -- An omitted word or part of a skipped passage, hidden.
    | MissingSlot
    | Mistake
    | HintedMistake
    | Start
    | Heard
    | HintStyle


type Note
    = NoNote
      -- Something was said before this word.
    | ExtraNote
      -- Corrected by the reciter after a mistake.
    | CorrectedNote
      -- Where Tilawa is following the reciter, also on a word already shown.
    | HereNote


look : Selection -> Progress -> Display -> Piece -> ( Style, Note )
look sel progress display piece =
    case piece of
        Marker _ ->
            ( MarkerStyle, NoNote )

        Word at _ ->
            let
                slip =
                    Practice.mark progress at |> Maybe.map Tilawa.slip

                hinted =
                    Set.member (key at) progress.hints

                recall =
                    display == Recall

                isMistake =
                    slip == Just Wrong || slip == Just Missing || slip == Just Sound

                -- Same precedence as the native painter's match.
                style =
                    if slip == Just Missing && recall && not hinted then
                        MissingSlot

                    else if (slip == Nothing || slip == Just Extra || slip == Just Sound) && recall && Practice.missing progress at then
                        MissingSlot

                    else if slip == Just Wrong && recall && not hinted then
                        WrongSlot

                    else if isMistake && hinted then
                        HintedMistake

                    else if isMistake && not recall then
                        Mistake

                    else if slip == Just Sound && Practice.shown sel progress at then
                        Mistake

                    else
                        plainStyle sel progress display hinted at

                note =
                    if Practice.following progress == Just at then
                        HereNote

                    else if Practice.corrected progress at then
                        CorrectedNote

                    else if slip == Just Extra then
                        ExtraNote

                    else
                        NoNote
            in
            ( style, note )


plainStyle : Selection -> Progress -> Display -> Bool -> Location -> Style
plainStyle sel progress display hinted at =
    if hinted then
        HintStyle

    else if Practice.given sel at then
        Given

    else if Practice.shown sel progress at then
        Heard

    else
        case ( display, Practice.inSelection sel at ) of
            ( Read, True ) ->
                Plain

            ( Read, False ) ->
                Outside

            ( Recall, True ) ->
                if at == sel.recall then
                    Start

                else
                    Hidden

            ( Recall, False ) ->
                OutsideHidden



-- VIEW


paper : String
paper =
    "#faf8f1"


ink : String
ink =
    "#192d29"


pine : String
pine =
    "#10594d"


muted : String
muted =
    "#5e716b"


gold : String
gold =
    "#ae813b"


red : String
red =
    "#ae382b"


{-| What a pointer landed on: a word, or just a line.
-}
type Target
    = OnWord Int Location
    | OnLine Int


{-| What surrounds the text: just the frame, or the full printed page.
-}
type Surround
    = Bare
    | Printed Running


{-| A full page's juz and surah names, and the hizb badges by line.
-}
type alias Running =
    { surah : String, juz : String, badges : List ( Int, List String ) }


view : Ornaments -> Surround -> Progress -> Display -> Sheet -> Html msg
view ornaments surround progress display sheet =
    let
        g =
            geometry sheet.data

        style =
            case surround of
                Bare ->
                    Compact

                Printed _ ->
                    Full

        frame =
            Ornaments.frame ornaments style g.opening

        extras =
            case surround of
                Bare ->
                    []

                Printed r ->
                    viewRunning ornaments g frame sheet r
    in
    Svg.svg
        [ A.viewBox ("0 0 " ++ f frame.width ++ " " ++ f frame.height)
        , A.preserveAspectRatio "xMidYMid meet"
        , A.class "sheet"
        , A.direction "ltr"
        , Html.Attributes.attribute "lang" "ar"
        , Html.Attributes.attribute "data-page" (String.fromInt sheet.data.number)
        ]
        (Ornaments.frameParts style frame
            ++ Svg.g [ A.transform ("translate(" ++ f frame.textX ++ " " ++ f frame.textY ++ ")") ]
                (List.indexedMap (viewLine ornaments sheet progress display g) sheet.data.lines)
            :: extras
        )


viewRunning : Ornaments -> Geometry -> Ornaments.Frame -> Sheet -> Running -> List (Svg msg)
viewRunning ornaments g frame sheet r =
    let
        m =
            Ornaments.margins ornaments g.opening

        label x anchor y value =
            Svg.text_ [ A.x (f x), A.y (f y), A.textAnchor anchor, A.fontSize (f m.text), A.fill ink, A.class "running" ] [ Svg.text value ]

        -- Badges go in the outer margin: right on odd pages, left on even ones.
        column =
            if modBy 2 sheet.data.number == 1 then
                m.badgeRight

            else
                m.badgeLeft

        unit =
            m.badgeWidth / ornaments.badge.width

        t =
            ornaments.badgeText

        badge ( index, lines ) =
            let
                middle =
                    frame.textY + bleed + (toFloat index + 0.5) * g.step

                top =
                    middle - ornaments.badge.height * unit / 2

                size =
                    t.height * unit / (toFloat (List.length lines) + 0.6)

                lineAt i value =
                    Svg.text_
                        [ A.x (f (column + (t.x + t.width / 2) * unit))
                        , A.y (f (top + t.y * unit + (toFloat i + 0.8) * size * 1.08))
                        , A.textAnchor "middle"
                        , A.fontSize (f size)
                        , A.fill ink
                        , A.class "running badge-text"
                        ]
                        [ Svg.text value ]
            in
            Svg.g [ A.class "badge", Html.Attributes.attribute "role" "img", Html.Attributes.attribute "aria-label" (String.join " " lines) ]
                (Svg.use [ A.xlinkHref "#hifz-badge", A.transform ("translate(" ++ f column ++ " " ++ f top ++ ") scale(" ++ f unit ++ ")") ] []
                    :: List.indexedMap lineAt lines
                )
    in
    [ label m.left "start" m.header r.surah
    , label m.right "end" m.header r.juz
    , label (frame.width / 2) "middle" m.footer (arabicDigits sheet.data.number)
    ]
        ++ List.map badge r.badges


{-| The running header and badges for a full page, from the book's index.
-}
running : List Chapter -> List Section -> Sheet -> Running
running chapters sections sheet =
    let
        first =
            words sheet.data |> List.head |> Maybe.map Tuple.second

        surah =
            first
                |> Maybe.andThen (\at -> chapters |> List.filter (\c -> c.number == at.surah) |> List.head)
                |> Maybe.map (\c -> "سورة " ++ c.arabic)
                |> Maybe.withDefault ""

        before at s =
            ( s.surah, s.ayah ) <= ( at.surah, at.ayah )

        juz =
            first
                |> Maybe.andThen (\at -> sections |> List.filter (before at) |> List.reverse |> List.head)
                |> Maybe.andThen (\s -> juzName s.juz)
                |> Maybe.withDefault ""

        lineOf s =
            words sheet.data
                |> List.filter (\( _, at ) -> at.surah == s.surah && at.ayah == s.ayah)
                |> List.head
                |> Maybe.map Tuple.first

        badges =
            sections
                |> List.filter (\s -> s.page == sheet.data.number)
                |> List.filterMap (\s -> Maybe.map2 (\line rub -> ( line, quarter rub )) (lineOf s) s.rub)
    in
    { surah = surah, juz = juz, badges = badges }


{-| The badge's words for the quarter `rub` begins, one per line.
-}
quarter : Int -> List String
quarter rub =
    let
        n =
            max 0 (rub - 1)

        hizb =
            n // 4 + 1
    in
    case modBy 4 n of
        0 ->
            if modBy 2 hizb == 1 then
                [ "الجزء", arabicDigits (hizb // 2 + 1) ]

            else
                [ "الحزب", arabicDigits hizb ]

        1 ->
            [ "ربع", "الحزب", arabicDigits hizb ]

        2 ->
            [ "نصف", "الحزب", arabicDigits hizb ]

        _ ->
            [ "ثلاثة أرباع", "الحزب", arabicDigits hizb ]


arabicDigits : Int -> String
arabicDigits n =
    String.fromInt n
        |> String.map (\c -> Char.fromCode (Char.toCode c - Char.toCode '0' + 0x0660))


juzName : Int -> Maybe String
juzName n =
    [ "الأول", "الثاني", "الثالث", "الرابع", "الخامس", "السادس", "السابع", "الثامن", "التاسع", "العاشر", "الحادي عشر", "الثاني عشر", "الثالث عشر", "الرابع عشر", "الخامس عشر", "السادس عشر", "السابع عشر", "الثامن عشر", "التاسع عشر", "العشرون", "الحادي والعشرون", "الثاني والعشرون", "الثالث والعشرون", "الرابع والعشرون", "الخامس والعشرون", "السادس والعشرون", "السابع والعشرون", "الثامن والعشرون", "التاسع والعشرون", "الثلاثون" ]
        |> List.drop (n - 1)
        |> List.head
        |> Maybe.map (\ordinal -> "الجزء " ++ ordinal)


f : Float -> String
f =
    String.fromFloat


viewLine : Ornaments -> Sheet -> Progress -> Display -> Geometry -> Int -> Content -> Svg msg
viewLine ornaments sheet progress display g index content =
    let
        top =
            bleed + toFloat index * g.step

        half =
            g.step / 2

        cy =
            top + half

        hit =
            Svg.rect
                [ A.x "0", A.y (f top), A.width (f width), A.height (f g.step), A.fill "transparent", A.class "hit", Html.Attributes.attribute "data-line" (String.fromInt index) ]
                []
    in
    case content of
        Heading surah title bounds ->
            Svg.g [ A.class "line", Html.Attributes.attribute "aria-label" ("Surah " ++ String.fromInt surah ++ " · سورة " ++ String.fromInt surah), Html.Attributes.attribute "role" "img" ]
                (let
                    -- Shrunk to the measure and most of the row, so the frame's
                    -- rules stay clear of it.
                    sx =
                        measure / width

                    sy =
                        g.step * 0.82 / ornaments.cartouche.height

                    cartoucheTop =
                        cy - ornaments.cartouche.height * sy / 2

                    t =
                        ornaments.title
                 in
                 [ hit
                 , Svg.use [ A.xlinkHref "#hifz-cartouche", A.transform ("matrix(" ++ String.join " " (List.map f [ sx, 0, 0, sy, center * (1 - sx), cartoucheTop ]) ++ ")") ] []
                 , centered "hifz-titles" title [ Html.Attributes.attribute "lang" "en" ] bounds (cartoucheTop + (t.y + t.height / 2) * sy) (t.height * sy * 0.9) (t.width * sx) ink
                 ]
                )

        Basmala glyphs bounds ->
            Svg.g [ A.class "line", Html.Attributes.attribute "aria-label" "بسم الله الرحمن الرحيم", Html.Attributes.attribute "role" "img" ]
                [ hit, centered "hifz-basmala" glyphs [] bounds cy (1.6 * half) 900 ink ]

        Text list ->
            let
                placed =
                    positions g list

                label =
                    placed
                        |> List.filterMap
                            (\( run, _, _ ) ->
                                case run.piece of
                                    Word at text ->
                                        if visibleText (Tuple.first (look sheet.selection progress display run.piece)) then
                                            Just text

                                        else
                                            Nothing

                                    Marker _ ->
                                        Nothing
                            )
                        |> String.join " "
            in
            Svg.g [ A.class "line", Html.Attributes.attribute "aria-label" label, Html.Attributes.attribute "role" "img", Html.Attributes.attribute "data-line" (String.fromInt index) ]
                (hit :: List.concatMap (viewRun sheet progress display g index top) placed)


visibleText : Style -> Bool
visibleText style =
    case style of
        WrongSlot ->
            False

        MissingSlot ->
            False

        Hidden ->
            False

        OutsideHidden ->
            False

        Start ->
            False

        MarkerStyle ->
            False

        Plain ->
            True

        Outside ->
            True

        Given ->
            True

        Mistake ->
            True

        HintedMistake ->
            True

        Heard ->
            True

        HintStyle ->
            True


viewRun : Sheet -> Progress -> Display -> Geometry -> Int -> Float -> ( Run, Float, Float ) -> List (Svg msg)
viewRun sheet progress display g line top ( run, left, right ) =
    let
        half =
            g.step / 2

        cy =
            top + half

        pad =
            min ((right - left) * 0.1) (half * 0.11)

        ( style, note ) =
            look sheet.selection progress display run.piece

        target =
            case run.piece of
                Word at _ ->
                    [ Html.Attributes.attribute "data-line" (String.fromInt line)
                    , Html.Attributes.attribute "data-at" (String.join ":" (List.map String.fromInt [ at.surah, at.ayah, at.word ]))
                    ]

                Marker _ ->
                    [ Html.Attributes.attribute "data-line" (String.fromInt line) ]

        hit =
            Svg.rect ([ A.x (f left), A.y (f top), A.width (f (right - left)), A.height (f g.step), A.fill "transparent", A.class "hit" ] ++ target) []

        text color =
            let
                k =
                    f (g.size / sheet.data.em)
            in
            Svg.path
                ([ A.d run.path
                 , A.transform ("translate(" ++ f left ++ " " ++ f (cy + g.size * 0.34) ++ ") scale(" ++ k ++ " -" ++ k ++ ")")
                 , A.fill color
                 , A.class "glyphs"
                 ]
                    ++ target
                )
                []

        slot =
            case style of
                WrongSlot ->
                    [ pill (left + pad) (right - pad) cy (half * 0.26) "#e8a597" target ]

                MissingSlot ->
                    [ dashed (left + pad) (right - pad) cy (half * 0.3) target ]

                Hidden ->
                    [ pill (left + pad) (right - pad) cy (half * 0.26) "#d8e2db" target ]

                OutsideHidden ->
                    [ pill (left + pad) (right - pad) cy (half * 0.26) "#eae7df" target ]

                Start ->
                    [ pill (left + pad) (right - pad) cy (half * 0.26) pine target ]

                Mistake ->
                    [ pill (left + pad) (right - pad) cy (half * 0.86) "#fbe1d9" target
                    , pill (left + pad) (right - pad) (top + half * 1.89) (half * 0.055) red target
                    , text red
                    ]

                HintedMistake ->
                    [ pill (left + pad) (right - pad) cy (half * 0.86) "#fbe1d9" target
                    , pill (left + pad) (right - pad) (top + half * 1.89) (half * 0.055) gold target
                    , text red
                    ]

                Given ->
                    [ text ink ]

                Plain ->
                    [ text ink ]

                Outside ->
                    [ text muted ]

                Heard ->
                    [ text pine ]

                HintStyle ->
                    [ text "#936019" ]

                MarkerStyle ->
                    case run.piece of
                        Marker bounds ->
                            let
                                baseline =
                                    cy + g.size * 0.34
                            in
                            medallion (left + (bounds.left + bounds.right) / 2 * g.size)
                                (baseline - (bounds.top + bounds.bottom) / 2 * g.size)
                                (max (bounds.right - bounds.left) (bounds.top - bounds.bottom) * g.size / 2)
                                ++ [ text "#33492d" ]

                        Word _ _ ->
                            [ text gold ]

        noteMark =
            case note of
                NoNote ->
                    []

                -- Right-to-left: the gap before a word is on its right.
                ExtraNote ->
                    [ caret right (top + half * 1.82) (half * 0.13) ]

                CorrectedNote ->
                    [ circle ((left + right) / 2) (top + half * 1.86) (half * 0.07) pine ]

                HereNote ->
                    [ pill (left + pad) (right - pad) (top + half * 1.88) (half * 0.05) pine [] ]
    in
    hit :: noteMark ++ slot


{-| The Madinah Mushaf's ayah marker: a pale disc tipped in pink above and
below, behind the marker glyph's ring and number.
-}
medallion : Float -> Float -> Float -> List (Svg msg)
medallion cx cy r =
    let
        tip dir =
            let
                base =
                    cy + dir * r * 0.7

                end =
                    cy + dir * r * 1.28

                w =
                    r * 0.3

                pt x y =
                    f x ++ " " ++ f y
            in
            Svg.path
                [ A.d
                    ("M"
                        ++ pt (cx - w) base
                        ++ "C"
                        ++ String.join " " [ pt (cx - w) (base + dir * r * 0.3), pt (cx - w * 0.2) (end - dir * r * 0.15), pt cx end ]
                        ++ "C"
                        ++ String.join " " [ pt (cx + w * 0.2) (end - dir * r * 0.15), pt (cx + w) (base + dir * r * 0.3), pt (cx + w) base ]
                        ++ "Z"
                    )
                , A.fill "#d966a8"
                ]
                []
    in
    [ tip -1, tip 1, circle cx cy (r * 0.97) "#e3e8db" ]


pill : Float -> Float -> Float -> Float -> String -> List (Svg.Attribute msg) -> Svg msg
pill left right cy h color extra =
    let
        r =
            min h ((right - left) / 2)
    in
    if r <= 0 then
        Svg.g [] []

    else
        Svg.rect ([ A.x (f left), A.y (f (cy - h)), A.width (f (right - left)), A.height (f (2 * h)), A.rx (f r), A.ry (f r), A.fill color ] ++ extra) []


dashed : Float -> Float -> Float -> Float -> List (Svg.Attribute msg) -> Svg msg
dashed left right cy h extra =
    let
        r =
            min h ((right - left) / 2)
    in
    if r <= 0 then
        Svg.g [] []

    else
        Svg.rect
            ([ A.x (f left)
             , A.y (f (cy - r))
             , A.width (f (right - left))
             , A.height (f (2 * r))
             , A.rx (f r)
             , A.ry (f r)
             , A.fill "transparent"
             , A.stroke red
             , A.strokeWidth (f (h * 0.2))
             , A.strokeDasharray (f (h * 0.45) ++ " " ++ f (h * 0.3))
             ]
                ++ extra
            )
            []


caret : Float -> Float -> Float -> Svg msg
caret x y size =
    Svg.polygon
        [ A.points (String.join " " [ f x ++ "," ++ f (y - size), f (x + size) ++ "," ++ f (y + size * 0.6), f (x - size) ++ "," ++ f (y + size * 0.6) ])
        , A.fill red
        ]
        []


circle : Float -> Float -> Float -> String -> Svg msg
circle x y r color =
    Svg.circle [ A.cx (f x), A.cy (f y), A.r (f r), A.fill color ] []


{-| Scale a glyph run so its ink fits `h` by `w`, centered.
-}
centered : String -> String -> List (Svg.Attribute msg) -> Ink -> Float -> Float -> Float -> String -> Svg msg
centered family glyphs extra bounds cy h w color =
    let
        scale =
            min (h / max 0.001 (bounds.top - bounds.bottom)) (w / max 0.001 (bounds.right - bounds.left))

        x =
            center - (bounds.left + bounds.right) * 0.5 * scale

        baseline =
            cy + (bounds.top + bounds.bottom) * 0.5 * scale
    in
    Svg.text_ ([ A.x (f x), A.y (f baseline), A.fontFamily family, A.fontSize (f scale), A.fill color, A.class "glyphs", A.direction "ltr", A.unicodeBidi "bidi-override" ] ++ extra) [ Svg.text glyphs ]
