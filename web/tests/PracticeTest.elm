module PracticeTest exposing (suite)

{-| The Rust practice tests (src/practice/tests.rs), ported so the web rules
stay tied to the native apps' behavior.
-}

import Book exposing (Location)
import Dict
import Expect
import Json.Decode as D
import Json.Encode as E
import Practice exposing (AfterStop(..), Hint(..), Meter(..), Place(..), Progress, Selection, Take(..), Tracking(..))
import Set
import Test exposing (Test, describe, test)
import Tilawa exposing (Check(..), Correction(..), Event, Lock(..), Mistake(..), Slip(..))


at : Int -> Location
at word =
    { surah = 2, ayah = 2, word = word }


selection : Selection
selection =
    let
        words =
            List.map (\i -> ( (i - 1) // 3, at i )) (List.range 1 6)
    in
    { surah = 2
    , first = 2
    , last = 2
    , words = words
    , members = Set.fromList (List.map (Tuple.second >> Book.key) words)
    }


word2 : Int -> Int -> Location
word2 ayah word =
    { surah = 2, ayah = ayah, word = word }


{-| Ayahs 1 to 4 of al-Baqarah, two words each, one line per ayah.
-}
ayahs : Selection
ayahs =
    let
        words =
            List.concatMap (\ayah -> List.map (\w -> ( ayah, word2 ayah w )) [ 1, 2 ]) (List.range 1 4)
    in
    Practice.selectFrom words { surah = 2, ayah = 1 } |> Maybe.withDefault selection


listening : Take
listening =
    Listening 0 Waiting Starting


shown : Selection -> Progress -> List Location
shown sel p =
    List.map Tuple.second sel.words |> List.filter (Practice.shown sel p)


{-| Feeds events in order to a live take at time 0, keeping the progress.
-}
run : Selection -> List Event -> Progress -> Progress
run sel events p =
    List.foldl (\event acc -> Tuple.second (Practice.receive sel 0 event ( listening, acc ))) p events


hint : Selection -> Hint -> Progress -> Progress
hint sel kind p =
    Practice.reveal sel kind p |> Maybe.withDefault p


locked : Location -> Location -> Event
locked start end =
    Tilawa.Position { audioMs = 0, state = Locked, observed = [ { word = end, spanStart = start } ], withdrawn = [] }


verdict : String -> Check -> Mistake -> Location -> Bool -> Event
verdict id state reason loc due =
    Tilawa.Checker { id = id, state = state, location = loc, reason = reason, confidence = 0.95, madd = Nothing, due = due }


encode : Location -> E.Value
encode l =
    E.object [ ( "surah", E.int l.surah ), ( "ayah", E.int l.ayah ), ( "word", E.int l.word ) ]


{-| Decodes like the host does, so these also cover the boundary.
-}
decode : List ( String, E.Value ) -> Event
decode fields =
    case D.decodeValue Tilawa.eventDecoder (E.object fields) of
        Ok event ->
            event

        Err error ->
            Debug.todo (D.errorToString error)


position : String -> List Location -> Event
position state withdrawn =
    decode
        [ ( "type", E.string "position" )
        , ( "state", E.string state )
        , ( "timeMs", E.int 400 )
        , ( "observed", E.list identity [ E.object [ ( "word", encode (at 3) ), ( "span", E.object [ ( "start", encode (at 2) ), ( "end", encode (at 3) ) ] ) ] ] )
        , ( "withdrawn", E.list encode withdrawn )
        ]


checker : String -> String -> Bool -> Location -> Event
checker id state due loc =
    decode
        [ ( "type", E.string "checker" )
        , ( "state", E.string state )
        , ( "due", E.bool due )
        , ( "id", E.string id )
        , ( "location", encode loc )
        , ( "errorClass", E.string "wrong_word" )
        , ( "confidence", E.float 0.9 )
        ]


suite : Test
suite =
    describe "Practice"
        [ test "quiet input waits for a sustained pause and resets on stop" <|
            \_ ->
                let
                    sample take ms rms =
                        Tuple.first (Practice.receive selection ms (Tilawa.Level rms) ( take, Practice.emptyProgress ))

                    silence =
                        sample listening 0 0

                    quiet =
                        sample silence 2000 0.001

                    loud =
                        sample quiet 2100 0.4

                    idle =
                        [ Preparing, LoadingModels, Finishing ToReview, Review, Ready, Denied, Failed ]
                in
                Expect.all
                    [ \_ -> Expect.equal silence (sample silence 1900 0.001)
                    , \_ -> Expect.equal (Listening 0 Waiting (Low 0)) quiet
                    , \_ -> Expect.equal (Listening 0 Waiting Silent) (sample quiet 4000 0.001)
                    , \_ -> Expect.equal (Listening 0 Waiting (Signal 5)) loud
                    , \_ -> Expect.equal (Listening 0 Waiting (QuietSince 2200)) (sample loud 2200 0)
                    , \_ -> Expect.equal idle (List.map (\take -> sample take 2300 0.5) idle)
                    ]
                    ()
        , test "off-page and ambiguous matches leave the selected passage hidden" <|
            \_ ->
                let
                    other =
                        { surah = 36, ayah = 3, word = 1 }

                    take =
                        Listening 0 Waiting (Signal 2)

                    step ( state, place ) ( results, p ) =
                        let
                            event =
                                Tilawa.Position { audioMs = 0, state = state, withdrawn = [], observed = [ { word = other, spanStart = at 1 } ] }

                            ( next, q ) =
                                Practice.receive selection 0 event ( take, p )
                        in
                        ( results ++ [ ( next, shown selection q ) ], q )

                    cases =
                        [ ( Tilawa.Ambiguous, Practice.Ambiguous ), ( Searching, Finding ), ( Locked, Elsewhere other ) ]
                in
                Expect.equal
                    (List.map (\( _, place ) -> ( Listening 0 (Update place 0) (Signal 2), [] )) cases)
                    (Tuple.first (List.foldl step ( [], Practice.emptyProgress ) cases))
        , test "confidence and self-correction control the selected note" <|
            \_ ->
                let
                    event state confidence =
                        decode
                            [ ( "type", E.string "checker" )
                            , ( "id", E.string "shadda" )
                            , ( "state", E.string state )
                            , ( "errorClass", E.string "missing_shadda" )
                            , ( "confidence", E.float confidence )
                            , ( "location", encode (at 2) )
                            ]

                    step ( state, confidence ) ( results, p ) =
                        let
                            q =
                                run selection [ event state confidence ] p

                            inspected =
                                if Practice.mistaken q (at 2) then
                                    Practice.inspect (at 2) q

                                else
                                    q
                        in
                        ( results ++ [ ( Practice.mistaken q (at 2), Practice.details inspected ) ], inspected )
                in
                Expect.equal
                    [ ( False, Nothing ), ( False, Nothing ), ( True, Just ( at 2, Flagged MissingShadda ) ), ( False, Nothing ) ]
                    (Tuple.first
                        (List.foldl step
                            ( [], Practice.emptyProgress )
                            [ ( "confirmed", 0.2 ), ( "suspected", 0.99 ), ( "confirmed", 0.95 ), ( "resolved", 0.95 ) ]
                        )
                    )
        , test "hints stop at the line and the end" <|
            \_ ->
                let
                    word =
                        hint selection HintWord Practice.emptyProgress

                    line =
                        hint selection HintLine word

                    all =
                        hint selection HintLine line
                in
                Expect.all
                    [ \_ -> Expect.equal [ at 1 ] (hinted word)
                    , \_ -> Expect.equal [ at 1, at 2, at 3 ] (hinted line)
                    , \_ -> Expect.equal 6 (List.length (hinted all))
                    , \_ -> Expect.equal Nothing (Practice.reveal selection HintWord all)
                    , \_ -> Expect.equal [] (shown selection all)
                    ]
                    ()
        , test "only locked spans advance and withdrawals hide words" <|
            \_ ->
                let
                    unlocked =
                        run selection (List.map (\state -> position state []) [ "acquiring", "ambiguous", "lost" ]) Practice.emptyProgress

                    following =
                        run selection [ position "locked" [] ] unlocked |> hint selection HintWord

                    withdrawn =
                        run selection [ position "lost" [ at 3 ] ] following
                in
                Expect.all
                    [ \_ -> Expect.equal Practice.emptyProgress unlocked

                    -- The word Tilawa is in is still being said.
                    , \_ -> Expect.equal [ at 2 ] (shown selection following)
                    , \_ -> Expect.equal [ at 1 ] (hinted following)
                    , \_ -> Expect.equal [ at 2 ] (shown selection withdrawn)
                    , \_ -> Expect.equal [ at 1, at 3 ] (hinted (hint selection HintWord withdrawn))
                    ]
                    ()
        , test "hints return to a skipped passage even after locking on its last word" <|
            \_ ->
                -- Yā-Sīn: Tilawa initially locks on 3:1 before reporting the skipped ayah.
                let
                    word ayah w =
                        { surah = 36, ayah = ayah, word = w }

                    sel =
                        Practice.newSelection
                            [ ( 5, word 2 2 ), ( 5, word 3 1 ), ( 5, word 3 2 ), ( 6, word 3 3 ), ( 6, word 4 1 ), ( 6, word 4 2 ), ( 7, word 4 3 ) ]
                            Nothing

                    skipped state due =
                        Tilawa.Checker { id = "36:3:1#1", state = state, location = word 3 1, reason = SkippedPassage, confidence = 0.95, madd = Nothing, due = due }
                in
                case sel of
                    Nothing ->
                        Expect.fail "selection"

                    Just s ->
                        let
                            p =
                                run s [ locked (word 2 2) (word 3 1), locked (word 4 1) (word 4 3), skipped Suspected True ] Practice.emptyProgress

                            single =
                                hint s HintWord p

                            confirmed =
                                run s [ skipped Confirmed False ] single |> hint s HintWord

                            lines =
                                hint s HintLine p
                        in
                        Expect.all
                            [ \_ -> Expect.equal [ word 3 1 ] (hinted single)
                            , \_ -> Expect.equal [ word 3 1, word 3 2 ] (hinted confirmed)
                            , \_ -> Expect.equal (hinted confirmed) (hinted lines)
                            , \_ -> Expect.equal [ word 3 1, word 3 2, word 3 3 ] (hinted (hint s HintLine lines))
                            , \_ -> Expect.equal (hinted (hint s HintAyah p)) (hinted (hint s HintLine lines))

                            -- Only the word still being said remains.
                            , \_ -> Expect.equal (Just ( 7, word 4 3 )) (List.head (Practice.remaining s (hint s HintLine lines)))
                            ]
                            ()
        , test "a selection ignores marks before its ayah" <|
            \_ ->
                case Practice.selectFrom ayahs.words { surah = 2, ayah = 2 } of
                    Nothing ->
                        Expect.fail "selection"

                    Just sel ->
                        let
                            p =
                                run sel [ checker "before" "confirmed" False (word2 1 2) ] Practice.emptyProgress
                        in
                        Expect.all
                            [ \_ -> Expect.equal ( 2, Just (word2 2 1) ) ( sel.first, Practice.startWord sel )
                            , \_ -> Expect.equal [] (Practice.marked p)
                            , \_ -> Expect.equal (Just ( 2, word2 2 1 )) (List.head (Practice.remaining sel p))
                            ]
                            ()
        , test "once following, a lock two ayahs away is ignored" <|
            \_ ->
                let
                    step event p =
                        Practice.receive ayahs 0 event ( listening, p )

                    following =
                        Listening 0 (Update Following 0) Starting

                    first =
                        step (locked (word2 3 1) (word2 3 2)) Practice.emptyProgress

                    onFirst =
                        run ayahs [ locked (word2 1 1) (word2 1 2) ] Practice.emptyProgress

                    away =
                        step (locked (word2 3 1) (word2 3 2)) onFirst

                    next =
                        run ayahs [ locked (word2 2 1) (word2 2 2) ] (Tuple.second away)

                    back =
                        run ayahs [ locked (word2 1 1) (word2 1 1) ] next
                in
                Expect.all
                    [ \_ -> Expect.equal ( following, Just (word2 3 2) ) (Tuple.mapSecond Practice.following first)
                    , \_ -> Expect.equal ( following, Just (word2 1 2) ) (Tuple.mapSecond Practice.following away)
                    , \_ -> Expect.equal (Just (word2 2 2)) (Practice.following next)
                    , \_ -> Expect.equal (Just (word2 1 1)) (Practice.following back)
                    ]
                    ()
        , test "a pronunciation mark clears when the reciter says the word again" <|
            \_ ->
                let
                    marked =
                        run selection
                            [ locked (at 1) (at 2)
                            , locked (at 1) (at 3)
                            , verdict "ghunna" Confirmed Ghunna (at 2) False
                            , verdict "wrong" Confirmed WrongWord (at 3) False
                            , locked (at 1) (at 4)
                            ]
                            Practice.emptyProgress

                    back =
                        run selection [ locked (at 1) (at 2) ] marked

                    again =
                        run selection [ verdict "again" Confirmed Ghunna (at 2) False ] back
                in
                Expect.all
                    [ \_ -> Expect.equal True (Practice.mistaken marked (at 2))
                    , \_ -> Expect.equal ( False, True ) ( Practice.mistaken back (at 2), Practice.mistaken back (at 3) )
                    , \_ -> Expect.equal True (Practice.mistaken again (at 2))
                    ]
                    ()
        , test "the live mark is the newest one near the reciter" <|
            \_ ->
                let
                    wrong =
                        Flagged WrongWord

                    first =
                        run ayahs [ locked (word2 1 1) (word2 1 2), checker "a" "confirmed" False (word2 1 1) ] Practice.emptyProgress

                    second =
                        run ayahs [ locked (word2 1 1) (word2 2 2), checker "b" "confirmed" False (word2 2 1) ] first

                    updated =
                        run ayahs [ checker "a" "confirmed" True (word2 1 1) ] second

                    next =
                        run ayahs [ locked (word2 3 1) (word2 3 2) ] updated

                    away =
                        run ayahs [ locked (word2 3 1) (word2 4 1) ] next

                    resolved =
                        run ayahs [ checker "c" "confirmed" False (word2 4 1), checker "c" "resolved" False (word2 4 1) ] away

                    skipped =
                        run ayahs [ verdict "skip" Confirmed SkippedPassage (word2 3 1) False, checker "d" "confirmed" False (word2 4 2) ] resolved
                in
                Expect.all
                    [ \_ -> Expect.equal (Just ( word2 1 1, wrong )) (Practice.liveMark first)
                    , \_ -> Expect.equal (Just ( word2 2 1, wrong )) (Practice.liveMark second)
                    , \_ -> Expect.equal (Just ( word2 2 1, wrong )) (Practice.liveMark updated)
                    , \_ -> Expect.equal (Just ( word2 2 1, wrong )) (Practice.liveMark next)
                    , \_ -> Expect.equal ( Nothing, True ) ( Practice.liveMark away, Practice.mistaken away (word2 2 1) )
                    , \_ -> Expect.equal Nothing (Practice.liveMark resolved)
                    , \_ -> Expect.equal (Just ( word2 3 1, Flagged SkippedPassage )) (Practice.liveMark skipped)
                    ]
                    ()
        , test "a new take keeps what shows and continues with what is left" <|
            \_ ->
                let
                    p =
                        run ayahs [ locked (word2 1 1) (word2 2 1), checker "m#1" "confirmed" False (word2 1 2), Tilawa.Finished ] Practice.emptyProgress

                    next =
                        Practice.resume ayahs p

                    marked =
                        run ayahs [ checker "m#1" "confirmed" False (word2 2 2) ] next

                    done =
                        run ayahs [ locked (word2 1 1) (word2 4 2), Tilawa.Finished ] Practice.emptyProgress
                in
                Expect.all
                    [ \_ -> Expect.equal (shown ayahs p) (shown ayahs next)
                    , \_ -> Expect.equal ( False, False ) ( Practice.reached ayahs next (word2 2 1), Practice.settled next )
                    , \_ -> Expect.equal 2 (Practice.passage ayahs next).first
                    , \_ -> Expect.equal ( True, True ) ( Practice.mistaken marked (word2 1 2), Practice.mistaken marked (word2 2 2) )
                    , \_ -> Expect.equal Practice.emptyProgress (Practice.resume ayahs done)
                    ]
                    ()
        , test "resolving an omission restores the next hint" <|
            \_ ->
                let
                    omission state =
                        verdict "missed" state OmittedWord (at 2) True

                    suspected =
                        hint selection HintWord Practice.emptyProgress
                            |> run selection [ position "locked" [], omission Suspected ]
                in
                Expect.all
                    [ \_ -> Expect.equal (Just ( 0, at 2 )) (List.head (Practice.remaining selection suspected))
                    , \_ -> Expect.equal (Just ( 0, at 3 )) (List.head (Practice.remaining selection (run selection [ omission Uncertain ] suspected)))
                    ]
                    ()
        , test "a checker updates only its own mark" <|
            \_ ->
                let
                    step ( id, state, ( due, loc ) ) ( results, p ) =
                        let
                            q =
                                run selection [ checker id state due loc ] p
                        in
                        ( results ++ [ ( List.length (Practice.marked q), Practice.mistaken q (at 2) ) ], q )
                in
                Expect.equal
                    [ ( 0, False ), ( 0, False ), ( 1, True ), ( 1, True ), ( 2, True ), ( 1, True ), ( 0, False ) ]
                    (Tuple.first
                        (List.foldl step
                            ( [], Practice.emptyProgress )
                            [ ( "a", "suspected", ( False, at 2 ) )
                            , ( "outside", "confirmed", ( True, at 7 ) )
                            , ( "a", "suspected", ( True, at 2 ) )
                            , ( "a", "confirmed", ( True, at 2 ) )
                            , ( "b", "confirmed", ( True, at 2 ) )
                            , ( "a", "resolved", ( False, at 2 ) )
                            , ( "b", "uncertain", ( False, at 2 ) )
                            ]
                        )
                    )
        , test "stop during startup does not restart listening" <|
            \_ ->
                let
                    finishing =
                        Finishing ToReview

                    cases =
                        [ ( Preparing, Tilawa.Loading, LoadingModels )
                        , ( LoadingModels, Tilawa.Starting, Preparing )
                        , ( Preparing, Tilawa.Listening, listening )
                        , ( finishing, Tilawa.Loading, finishing )
                        , ( finishing, Tilawa.Starting, finishing )
                        , ( Preparing, Tilawa.Denied, Denied )
                        , ( Preparing, Tilawa.Failed, Failed )
                        , ( listening, Tilawa.Finished, Review )
                        , ( finishing, Tilawa.Listening, finishing )
                        , ( finishing, Tilawa.Finished, Review )
                        ]
                in
                Expect.equal
                    (List.map (\( _, _, expected ) -> expected) cases)
                    (List.map (\( take, event, _ ) -> Tuple.first (Practice.receive selection 0 event ( take, Practice.emptyProgress ))) cases)
        , test "delay tracks audio positions and resets on stop" <|
            \_ ->
                let
                    receive now event take =
                        Tuple.first (Practice.receive selection now event ( take, Practice.emptyProgress ))

                    following =
                        receive 1750 (position "locked" []) listening
                in
                Expect.all
                    [ \_ -> Expect.equal (Listening 0 (Update Following 1350) Starting) following
                    , \_ -> Expect.equal (Listening 0 (Update Finding 1500) Starting) (receive 1900 (position "lost" []) following)
                    , \_ -> Expect.equal (Listening 0 (Update Following 0) Starting) (receive 0 (position "locked" []) listening)
                    , \_ -> Expect.equal (Finishing ToReview) (receive 0 (position "locked" []) (Finishing ToReview))
                    ]
                    ()
        , test "a word shows once the next word starts or the take ends" <|
            \_ ->
                let
                    started =
                        run selection [ locked (at 1) (at 1) ] Practice.emptyProgress

                    next =
                        run selection [ locked (at 1) (at 2) ] started

                    -- A jump over two words holds the page there, and leaves the word it cut off hidden.
                    jumped =
                        run selection [ locked (at 4) (at 5) ] next

                    ( take, ended ) =
                        Practice.receive selection 0 Tilawa.Finished ( listening, jumped )
                in
                Expect.all
                    [ \_ -> Expect.equal [] (shown selection started)
                    , \_ -> Expect.equal [ at 1 ] (shown selection next)
                    , \_ -> Expect.equal [ at 1 ] (shown selection jumped)
                    , \_ -> Expect.equal Review take
                    , \_ -> Expect.equal [ at 1, at 4, at 5 ] (shown selection ended)
                    ]
                    ()
        , test "a suspected wrong word waits for the verdict" <|
            \_ ->
                let
                    wrong state =
                        verdict "w" state WrongWord (at 2) False

                    suspected =
                        run selection [ locked (at 1) (at 3), wrong Suspected ] Practice.emptyProgress

                    confirmed =
                        run selection [ wrong Confirmed ] suspected

                    resolved =
                        run selection [ wrong Resolved ] suspected
                in
                Expect.all
                    [ \_ -> Expect.equal [ at 1 ] (shown selection suspected)
                    , \_ -> Expect.equal (Just Wrong) (Practice.mark confirmed (at 2) |> Maybe.map Tilawa.slip)

                    -- Opening a wrong word reveals it.
                    , \_ -> Expect.equal [ at 2 ] (hinted (Practice.inspect (at 2) confirmed))
                    , \_ -> Expect.equal [ at 1, at 2 ] (shown selection resolved)
                    , \_ -> Expect.equal True (Practice.corrected resolved (at 2))
                    , \_ -> Expect.equal True (Practice.corrected (run selection [ Tilawa.Finished ] resolved) (at 2))
                    ]
                    ()
        , test "the followed word is marked while live even when already shown" <|
            \_ ->
                let
                    ahead =
                        run selection [ locked (at 1) (at 4) ] Practice.emptyProgress

                    -- Repeating from word 2: it shows already, and the mark moves back to it.
                    repeated =
                        run selection [ locked (at 2) (at 2) ] ahead
                in
                Expect.all
                    [ \_ -> Expect.equal Nothing (Practice.following Practice.emptyProgress)
                    , \_ -> Expect.equal (Just (at 4)) (Practice.following ahead)
                    , \_ -> Expect.equal (Just (at 2)) (Practice.following repeated)
                    , \_ -> Expect.equal True (List.member (at 2) (shown selection repeated))
                    , \_ -> Expect.equal Nothing (Practice.following (run selection [ Tilawa.Finished ] repeated))
                    ]
                    ()
        , test "words after a skip wait until the reciter stops and drop when they go back" <|
            \_ ->
                let
                    skip state =
                        verdict "s" state SkippedPassage (at 2) False

                    skipped =
                        run selection [ locked (at 1) (at 2), locked (at 4) (at 6), skip Confirmed ] Practice.emptyProgress

                    back =
                        run selection [ locked (at 2) (at 3), skip Resolved ] skipped

                    again =
                        run selection [ locked (at 3) (at 5) ] back
                in
                Expect.all
                    [ \_ -> Expect.equal [ at 1 ] (shown selection skipped)

                    -- The skipped words are outlined up to where the reciter resumed.
                    , \_ -> Expect.equal [ 2, 3 ] (List.filter (at >> Practice.missing skipped) (List.range 1 6))
                    , \_ -> Expect.equal [ at 1, at 4, at 5, at 6 ] (shown selection (run selection [ Tilawa.Finished ] skipped))

                    -- Going back drops what was said past the skip: it has to be said again.
                    , \_ -> Expect.equal [ at 1, at 2 ] (shown selection back)
                    , \_ -> Expect.equal False (Practice.missing back (at 2))
                    , \_ -> Expect.equal [ at 1, at 2, at 3, at 4 ] (shown selection again)
                    ]
                    ()
        , test "one missed word does not hold the page" <|
            \_ ->
                let
                    p =
                        run selection [ locked (at 1) (at 2), locked (at 3) (at 5) ] Practice.emptyProgress

                    omitted =
                        run selection [ verdict "o" Confirmed OmittedWord (at 2) False ] p
                in
                Expect.all
                    [ \_ -> Expect.equal [ at 1, at 3, at 4 ] (shown selection p)
                    , \_ -> Expect.equal ( True, False ) ( Practice.missing omitted (at 2), Practice.missing omitted (at 3) )
                    ]
                    ()
        , test "a word shows after a short dwell even through a pause" <|
            \_ ->
                let
                    at_ ms event p =
                        Tuple.second (Practice.receive selection ms event ( listening, p ))

                    started =
                        Practice.emptyProgress
                            |> at_ 0 (locked (at 1) (at 2))
                            -- Reporting the same word again keeps when it started.
                            |> at_ 300 (locked (at 1) (at 2))
                            |> at_ 399 (Tilawa.Level 0)

                    dwelled =
                        at_ 400 (Tilawa.Level 0) started
                in
                Expect.all
                    [ \_ -> Expect.equal [ at 1 ] (shown selection started)
                    , \_ -> Expect.equal [ at 1, at 2 ] (shown selection dwelled)

                    -- It stays once the next lock covers it.
                    , \_ -> Expect.equal [ at 1, at 2 ] (shown selection (at_ 450 (locked (at 2) (at 3)) dwelled))

                    -- Tilawa may lock on a word before noticing the reciter skipped past it.
                    , \_ -> Expect.equal [ at 1 ] (shown selection (at_ 450 (locked (at 4) (at 5)) dwelled))

                    -- A withdrawn word hides again.
                    , \_ -> Expect.equal [ at 1 ] (shown selection (at_ 500 (position "lost" [ at 2 ]) dwelled))
                    ]
                    ()
        ]


hinted : Progress -> List Location
hinted p =
    Set.toList p.hints |> List.map (\( surah, ayah, word ) -> { surah = surah, ayah = ayah, word = word })
