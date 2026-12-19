module Ornaments exposing
    ( Box
    , Frame
    , Margins
    , Ornaments
    , PageStyle(..)
    , decoder
    , defs
    , frame
    , frameParts
    , margins
    , resolve
    , styleCode
    , styleFromCode
    )

{-| The Madinah-style ornaments from `ornaments.json`, shared with the native
reader: the frame around a page, the surah cartouche and the hizb badge.
-}

import Json.Decode as D exposing (Decoder)
import Svg exposing (Svg)
import Svg.Attributes as A



-- DATA


type alias Layer =
    { fill : String, d : String }


type alias Art =
    { width : Float, height : Float, layers : List Layer }


{-| `x`, `y`, `width` and `height`.
-}
type alias Box =
    { x : Float, y : Float, width : Float, height : Float }


type Piece
    = Band
    | Corner


type Part
    = Rect Box String
      -- An art mapped by the SVG matrix a b c d e f.
    | Place Piece (List Float)


{-| A page laid out in one style: `width` by `height` in page units, with the
1200-unit text block starting at `textX`, `textY`.
-}
type alias Frame =
    { width : Float, height : Float, textX : Float, textY : Float, parts : List Part }


{-| What a full page adds around its frame.
-}
type alias Margins =
    { header : Float
    , footer : Float
    , text : Float
    , left : Float
    , right : Float
    , badgeLeft : Float
    , badgeRight : Float
    , badgeWidth : Float
    }


type alias Ornaments =
    { band : Art
    , corner : Art
    , cartouche : Art
    , title : Box
    , badge : Art
    , badgeText : Box
    , full : { opening : ( Frame, Margins ), regular : ( Frame, Margins ) }
    , compact : { opening : Frame, regular : Frame }
    }


type PageStyle
    = Full
    | Compact


styleCode : PageStyle -> String
styleCode style =
    case style of
        Full ->
            "full"

        Compact ->
            "compact"


styleFromCode : String -> Maybe PageStyle
styleFromCode code =
    case code of
        "full" ->
            Just Full

        "compact" ->
            Just Compact

        _ ->
            Nothing


{-| The chosen style, or the window's default: full pages need a short side
of at least 600 pixels, which tablets have and phones don't.
-}
resolve : Maybe PageStyle -> { width : Float, height : Float } -> PageStyle
resolve choice viewport =
    case choice of
        Just style ->
            style

        Nothing ->
            if min viewport.width viewport.height >= 600 then
                Full

            else
                Compact


frame : Ornaments -> PageStyle -> Bool -> Frame
frame o style opening =
    case ( style, opening ) of
        ( Full, True ) ->
            Tuple.first o.full.opening

        ( Full, False ) ->
            Tuple.first o.full.regular

        ( Compact, True ) ->
            o.compact.opening

        ( Compact, False ) ->
            o.compact.regular


margins : Ornaments -> Bool -> Margins
margins o opening =
    Tuple.second
        (if opening then
            o.full.opening

         else
            o.full.regular
        )



-- DECODE


pair : Decoder ( Float, Float )
pair =
    D.map2 Tuple.pair (D.index 0 D.float) (D.index 1 D.float)


box : Decoder Box
box =
    D.map4 Box (D.index 0 D.float) (D.index 1 D.float) (D.index 2 D.float) (D.index 3 D.float)


art : Decoder Art
art =
    D.map2 (\( w, h ) layers -> Art w h layers)
        (D.field "size" pair)
        (D.field "layers" (D.list (D.map2 Layer (D.field "fill" D.string) (D.field "d" D.string))))


part : Decoder Part
part =
    D.field "kind" D.string
        |> D.andThen
            (\kind ->
                case kind of
                    "rect" ->
                        D.map2 Rect (D.field "rect" box) (D.field "fill" D.string)

                    "art" ->
                        D.map2 Place
                            (D.field "piece" D.string
                                |> D.andThen
                                    (\piece ->
                                        case piece of
                                            "band" ->
                                                D.succeed Band

                                            "corner" ->
                                                D.succeed Corner

                                            other ->
                                                D.fail ("unknown piece " ++ other)
                                    )
                            )
                            (D.field "matrix" (D.list D.float))

                    other ->
                        D.fail ("unknown part " ++ other)
            )


frameDecoder : Decoder Frame
frameDecoder =
    D.map3 (\( w, h ) ( x, y ) parts -> Frame w h x y parts)
        (D.field "size" pair)
        (D.field "text" pair)
        (D.field "parts" (D.list part))


marginsDecoder : Decoder Margins
marginsDecoder =
    D.map5 (\header footer text ( left, right ) ( badgeLeft, badgeRight ) -> Margins header footer text left right badgeLeft badgeRight)
        (D.field "header" D.float)
        (D.field "footer" D.float)
        (D.field "text" D.float)
        (D.field "edges" pair)
        (D.field "badge" pair)
        |> D.andThen (\make -> D.map make (D.field "badge_width" D.float))


fullDecoder : Decoder ( Frame, Margins )
fullDecoder =
    D.map2 Tuple.pair (D.field "frame" frameDecoder) (D.field "margins" marginsDecoder)


decoder : Decoder Ornaments
decoder =
    D.map8 Ornaments
        (D.field "band" art)
        (D.field "corner" art)
        (D.field "cartouche" art)
        (D.field "title" box)
        (D.field "badge" art)
        (D.field "badge_text" box)
        (D.field "full" (D.map2 (\opening regular -> { opening = opening, regular = regular }) (D.field "opening" fullDecoder) (D.field "regular" fullDecoder)))
        (D.field "compact" (D.map2 (\opening regular -> { opening = opening, regular = regular }) (D.field "opening" frameDecoder) (D.field "regular" frameDecoder)))



-- VIEW


{-| Every art once, for pages to place with `<use>`. Render it a single time
in the document.
-}
defs : Ornaments -> Svg msg
defs o =
    let
        group id a =
            Svg.g [ A.id id ] (List.map (\l -> Svg.path [ A.d l.d, A.fill l.fill ] []) a.layers)
    in
    Svg.svg [ A.width "0", A.height "0", A.style "position:absolute" ]
        [ Svg.defs []
            [ group "hifz-band" o.band
            , group "hifz-corner" o.corner
            , group "hifz-cartouche" o.cartouche
            , group "hifz-badge" o.badge
            ]
        ]


frameParts : PageStyle -> Frame -> List (Svg msg)
frameParts style f =
    let
        sheet =
            case style of
                -- A full page is a sheet of paper with the frame on it.
                Full ->
                    [ Svg.rect [ A.width (String.fromFloat f.width), A.height (String.fromFloat f.height), A.fill "#fdfdfb" ] [] ]

                Compact ->
                    []

        draw p =
            case p of
                Rect r fill ->
                    Svg.rect
                        [ A.x (String.fromFloat r.x)
                        , A.y (String.fromFloat r.y)
                        , A.width (String.fromFloat r.width)
                        , A.height (String.fromFloat r.height)
                        , A.fill fill
                        ]
                        []

                Place piece matrix ->
                    Svg.use
                        [ A.xlinkHref
                            (case piece of
                                Band ->
                                    "#hifz-band"

                                Corner ->
                                    "#hifz-corner"
                            )
                        , A.transform ("matrix(" ++ String.join " " (List.map String.fromFloat matrix) ++ ")")
                        ]
                        []
    in
    sheet ++ List.map draw f.parts
