module Sheet exposing
    ( Content(..)
    , Ink
    , Line
    , PageData
    , Piece(..)
    , Run
    , Sheet
    , Target(..)
    , build
    , lastWord
    , lineSurah
    , pageDataDecoder
    , select
    , view
    , wordText
    )

{-| One Mushaf page: its measured lines, the current selection, and how
each word looks for the current take. Geometry matches the native painter:
a 1200-unit wide page with fixed line steps.
-}

import Book exposing (Location, key)
import Html exposing (Html)
import Html.Attributes
import Json.Decode as D exposing (Decoder)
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
    = Marker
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
            , D.succeed Marker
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

                                Marker ->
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

                    Marker ->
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

                            Marker ->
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
        Marker ->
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


view : Progress -> Display -> Sheet -> Html msg
view progress display sheet =
    let
        g =
            geometry sheet.data

        count =
            List.length sheet.data.lines

        height =
            toFloat count * g.step + 2 * bleed
    in
    Svg.svg
        [ A.viewBox ("-4 -4 " ++ String.fromFloat (width + 8) ++ " " ++ String.fromFloat (height + 8))
        , A.preserveAspectRatio "xMidYMid meet"
        , A.class "sheet"
        , A.direction "ltr"
        , Html.Attributes.attribute "lang" "ar"
        , Html.Attributes.attribute "data-page" (String.fromInt sheet.data.number)
        ]
        (Svg.rect
            [ A.x "-3", A.y "-3", A.width (String.fromFloat (width + 6)), A.height (String.fromFloat (height + 6)), A.fill "none", A.stroke pine, A.strokeWidth "2" ]
            []
            :: Svg.rect
                [ A.x "0", A.y "0", A.width (String.fromFloat width), A.height (String.fromFloat height), A.fill "none", A.stroke gold, A.strokeWidth "1.4" ]
                []
            :: List.indexedMap (viewLine sheet progress display g) sheet.data.lines
        )


f : Float -> String
f =
    String.fromFloat


viewLine : Sheet -> Progress -> Display -> Geometry -> Int -> Content -> Svg msg
viewLine sheet progress display g index content =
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
                ([ hit
                 , pill 12 1188 cy (half * 0.84) "#e1ece4" []
                 ]
                    ++ List.concatMap
                        (\x ->
                            [ circle x cy (half * 0.31) gold, circle x cy (half * 0.22) pine, circle x cy (half * 0.09) paper ]
                        )
                        [ 158, 1042 ]
                    ++ [ centered "hifz-titles" title [ Html.Attributes.attribute "lang" "en" ] bounds cy (1.38 * half) ]
                )

        Basmala glyphs bounds ->
            Svg.g [ A.class "line", Html.Attributes.attribute "aria-label" "بسم الله الرحمن الرحيم", Html.Attributes.attribute "role" "img" ]
                [ hit, centered "hifz-basmala" glyphs [] bounds cy (1.6 * half) ]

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

                                    Marker ->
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

                Marker ->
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


{-| Scale a glyph run so its ink fits the height and 900 units of width, centered.
-}
centered : String -> String -> List (Svg.Attribute msg) -> Ink -> Float -> Float -> Svg msg
centered family glyphs extra bounds cy h =
    let
        scale =
            min (h / max 0.001 (bounds.top - bounds.bottom)) (900 / max 0.001 (bounds.right - bounds.left))

        x =
            center - (bounds.left + bounds.right) * 0.5 * scale

        baseline =
            cy + (bounds.top + bounds.bottom) * 0.5 * scale
    in
    Svg.text_ ([ A.x (f x), A.y (f baseline), A.fontFamily family, A.fontSize (f scale), A.fill pine, A.class "glyphs", A.direction "ltr", A.unicodeBidi "bidi-override" ] ++ extra) [ Svg.text glyphs ]
