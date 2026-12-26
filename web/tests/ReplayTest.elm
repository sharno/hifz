module ReplayTest exposing (suite)

{-| Replays Tilawa's events from real Yā-Sīn recitations (recorded by
desktop/examples/replay.rs --record=web/tests) and checks the web reader
reaches the same states as the native one after every event.
-}

import Book exposing (Location)
import Expect
import Json.Decode as D exposing (Decoder)
import Practice exposing (Meter(..), Place(..), Progress, Selection, Take(..), Tracking(..))
import Replays
import Test exposing (Test, describe, test)
import Tilawa exposing (Correction, Event)


type alias Recording =
    { name : String
    , start : { surah : Int, ayah : Int }
    , words : List Location
    , steps : List ( Float, Event )
    , checkpoints : List Checkpoint
    }


type alias Checkpoint =
    { after : Int
    , stage : String
    , shown : List String
    , marks : List String
    , live : Maybe String
    }


recording : Decoder Recording
recording =
    D.map5 Recording
        (D.field "name" D.string)
        (D.field "start" (D.map2 (\surah ayah -> { surah = surah, ayah = ayah }) (D.field "surah" D.int) (D.field "ayah" D.int)))
        (D.field "words" (D.list Book.locationDecoder))
        (D.field "steps" (D.list (D.map2 Tuple.pair (D.field "ms" D.float) (D.field "event" Tilawa.eventDecoder))))
        (D.field "checkpoints"
            (D.list
                (D.map5 Checkpoint
                    (D.field "after" D.int)
                    (D.field "stage" D.string)
                    (D.field "shown" (D.list D.string))
                    (D.field "marks" (D.list D.string))
                    (D.field "live" (D.nullable D.string))
                )
            )
        )


suite : Test
suite =
    describe "Recorded recitations" (List.indexedMap check Replays.recordings)


check : Int -> String -> Test
check index json =
    case D.decodeString recording json of
        Err error ->
            test ("recording " ++ String.fromInt index) <|
                \_ -> Expect.fail (D.errorToString error)

        Ok r ->
            test r.name <|
                \_ ->
                    case Practice.selectFrom (List.map (Tuple.pair 0) r.words) r.start of
                        Nothing ->
                            Expect.fail "The recording's start is not in its words"

                        Just sel ->
                            Expect.equalLists r.checkpoints (replay sel r.steps)


{-| Checkpoints wherever the reader's state changed, like the recorder keeps them.
-}
replay : Selection -> List ( Float, Event ) -> List Checkpoint
replay sel steps =
    let
        step ( ms, event ) ( index, ( take, progress ), kept ) =
            let
                ( next, p ) =
                    Practice.receive sel ms event ( take, progress )

                current =
                    snapshot sel index next p

                changed =
                    case kept of
                        last :: _ ->
                            { last | after = index } /= current

                        [] ->
                            True
            in
            ( index + 1
            , ( next, p )
            , if changed then
                current :: kept

              else
                kept
            )

        ( _, _, checkpoints ) =
            List.foldl step ( 0, ( Listening 0 Waiting Starting, Practice.emptyProgress ), [] ) steps
    in
    List.reverse checkpoints


snapshot : Selection -> Int -> Take -> Progress -> Checkpoint
snapshot sel index take progress =
    { after = index
    , stage = stage take
    , shown = sel.words |> List.map Tuple.second |> List.filter (Practice.shown sel progress) |> List.map key
    , marks = Practice.marked progress |> List.map mark |> List.sort
    , live = Practice.liveMark progress |> Maybe.map mark
    }


mark : ( Location, Correction ) -> String
mark ( at, c ) =
    key at ++ " " ++ Tuple.first (Tilawa.names c)


stage : Take -> String
stage take =
    case take of
        Ready ->
            "ready"

        Preparing ->
            "preparing"

        LoadingModels ->
            "loading"

        Listening _ Waiting _ ->
            "waiting"

        Listening _ (Update at delay) _ ->
            place at ++ " " ++ String.fromInt (round delay)

        Finishing _ ->
            "finishing"

        Review ->
            "review"

        Denied ->
            "denied"

        Failed ->
            "failed"


place : Place -> String
place at =
    case at of
        Finding ->
            "finding"

        Practice.Ambiguous ->
            "ambiguous"

        Elsewhere location ->
            "elsewhere " ++ key location

        Following ->
            "following"


key : Location -> String
key at =
    String.join ":" (List.map String.fromInt [ at.surah, at.ayah, at.word ])
