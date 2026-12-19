module Practice exposing
    ( AfterStop(..)
    , Display(..)
    , Hint(..)
    , Meter(..)
    , Place(..)
    , Progress
    , Selection
    , Take(..)
    , Tracking(..)
    , active
    , corrected
    , details
    , emptyProgress
    , following
    , given
    , inSelection
    , inspect
    , mark
    , marked
    , missing
    , mistaken
    , newSelection
    , receive
    , remaining
    , reveal
    , selectFrom
    , shown
    , shownCount
    )

{-| A recitation take: its lifecycle and what the reader has revealed. The
rules match the native apps' shared Rust core.
-}

import Book exposing (Key, Location, key)
import Dict exposing (Dict)
import Set exposing (Set)
import Tilawa exposing (Check(..), Correction(..), Event, Lock(..), Mistake(..), Slip(..), Verdict)



-- SELECTION


type alias Selection =
    { surah : Int
    , first : Int
    , last : Int

    -- (line, word) in reading order.
    , words : List ( Int, Location )
    , members : Set Key

    -- The first word recited from memory. Tilawa can only be told where an
    -- ayah starts, so a restart inside an ayah keeps its earlier words on the
    -- page as a read-in. Reading them aloud lets Tilawa find the reciter at once.
    , recall : Location
    }


selectFrom : List ( Int, Location ) -> Location -> Maybe Selection
selectFrom all recall =
    let
        opening =
            key { recall | word = 1 }

        words =
            List.filter (\( _, at ) -> at.surah == recall.surah && key at >= opening) all
    in
    Maybe.map2
        (\( _, first ) ( _, last ) ->
            { surah = recall.surah
            , first = first.ayah
            , last = last.ayah
            , words = words
            , members = Set.fromList (List.map (Tuple.second >> key) words)
            , recall = recall
            }
        )
        (List.head words)
        (List.head (List.reverse words))


{-| Start at the preferred ayah when the page has it, otherwise at the
beginning of the page's first surah.
-}
newSelection : List ( Int, Location ) -> Maybe { surah : Int, ayah : Int } -> Maybe Selection
newSelection words preferred =
    let
        onPage v =
            List.any (\( _, at ) -> at.surah == v.surah && at.ayah >= v.ayah) words

        start =
            case preferred of
                Just v ->
                    if onPage v then
                        Just v

                    else
                        Nothing

                Nothing ->
                    Nothing
    in
    List.head words
        |> Maybe.andThen
            (\( _, firstWord ) ->
                let
                    verse =
                        Maybe.withDefault { surah = firstWord.surah, ayah = 1 } start
                in
                selectFrom words { surah = verse.surah, ayah = verse.ayah, word = 1 }
            )


inSelection : Selection -> Location -> Bool
inSelection sel at =
    Set.member (key at) sel.members


{-| A read-in word: shown from the start, never hidden or hinted.
-}
given : Selection -> Location -> Bool
given sel at =
    key at < key sel.recall && inSelection sel at


fromRecall : Selection -> List ( Int, Location )
fromRecall sel =
    List.filter (\( _, at ) -> key at >= key sel.recall) sel.words



-- TAKE


type Take
    = Ready
    | Preparing
    | LoadingModels
    | Listening Float Tracking Meter
    | Finishing AfterStop
    | Review
    | Denied
    | Failed


type AfterStop
    = ToReview
    | Turn Int
      -- Turned while listening: open the page and keep listening there.
    | Continue Int
    | Restart Location


type Tracking
    = Waiting
      -- The place and the estimated feedback delay in milliseconds.
    | Update Place Float


type Place
    = Finding
    | Ambiguous
    | Elsewhere Location
    | Following


type Meter
    = Starting
    | QuietSince Float
      -- Quiet for 2 s. Before Tilawa finds the reciter, the mic may be too quiet.
    | Low Float
      -- Quiet for 4 s. A reciter Tilawa is following is probably stuck.
    | Silent
    | Signal Int


type Display
    = Read
    | Recall


type Hint
    = HintWord
    | HintLine
    | HintAyah


active : Take -> Bool
active take =
    case take of
        Preparing ->
            True

        LoadingModels ->
            True

        Listening _ _ _ ->
            True

        Finishing _ ->
            True

        Ready ->
            False

        Review ->
            False

        Denied ->
            False

        Failed ->
            False


sample : Float -> Float -> Meter -> Meter
sample rms now meter =
    let
        -- Roughly -50 dBFS. A short pause between words should only lower the bars.
        bars =
            List.length (List.filter (\min -> rms >= min) [ 0.003, 0.01, 0.03, 0.1, 0.3 ])
    in
    if bars > 0 then
        Signal bars

    else
        case meter of
            Starting ->
                QuietSince now

            Signal _ ->
                QuietSince now

            QuietSince start ->
                if now - start >= 4000 then
                    Silent

                else if now - start >= 2000 then
                    Low start

                else
                    meter

            Low start ->
                if now - start >= 4000 then
                    Silent

                else
                    meter

            Silent ->
                meter



-- PROGRESS


type Phase
    = Live
      -- The take ended: every recited word shows, including those after a skip.
    | Settled


{-| How long Tilawa stays on a word before it shows, in milliseconds. Tilawa
reports a word a few hundred milliseconds into it, so this is about when a
short word ends. Waiting for the next word instead hid the last word through
every pause.
-}
dwell : Float
dwell =
    400


{-| The word Tilawa is on. Tilawa reports a word from its first sound.
-}
type Saying
    = -- Tilawa reached the word at this time.
      Started Location Float
      -- Tilawa stayed on it for dwell, so it shows. It counts as recited only
      -- once the next lock covers it or the take ends: Tilawa sometimes locks
      -- on a word briefly before noticing the reciter skipped past it.
    | Ripe Location


sayingAt : Saying -> Location
sayingAt saying =
    case saying of
        Started at _ ->
            at

        Ripe at ->
            at


{-| What the reciter has said of the selection, and what the page may show of it.
-}
type alias Progress =
    { -- Words said and moved past.
      recited : Set Key
    , saying : Maybe Saying

    -- Open wrong- and extra-word suspicions. Their words wait for Tilawa's verdict.
    , suspected : Dict String Location

    -- Words the reciter corrected on their own.
    , corrected : Set Key
    , hints : Set Key
    , marks : Dict String ( Location, Correction )
    , expanded : Maybe Location
    , phase : Phase
    }


emptyProgress : Progress
emptyProgress =
    { recited = Set.empty
    , saying = Nothing
    , suspected = Dict.empty
    , corrected = Set.empty
    , hints = Set.empty
    , marks = Dict.empty
    , expanded = Nothing
    , phase = Live
    }


{-| Whether the page shows this word as recited. While live, the page fills
in reading order: words recited after a skipped passage stay hidden. They
show if the reciter stops there, and are dropped if they go back.
-}
shown : Selection -> Progress -> Location -> Bool
shown sel p at =
    said p at
        && not (List.member at (Dict.values p.suspected))
        && (p.phase
                == Settled
                || (case frontier sel p of
                        Nothing ->
                            True

                        Just end ->
                            key at < key end
                   )
           )


said : Progress -> Location -> Bool
said p at =
    Set.member (key at) p.recited || p.saying == Just (Ripe at)


{-| The first recited word after a skip, if any. A skip is a run of two or more
unsaid words, or one Tilawa reported. Tilawa takes a few words to report
one, and a single missed word is outlined instead of holding the page.
-}
frontier : Selection -> Progress -> Maybe Location
frontier sel p =
    let
        reached at =
            said p at || Set.member (key at) p.hints

        -- The unsaid run since the last said word: its length, and whether Tilawa
        -- flagged it. Nothing until the first said word, where the reciter began.
        go run words =
            case words of
                [] ->
                    Nothing

                ( _, at ) :: rest ->
                    case ( reached at, run ) of
                        ( True, Just ( n, flagged ) ) ->
                            if n >= 2 || flagged then
                                Just at

                            else
                                go (Just ( 0, False )) rest

                        ( True, Nothing ) ->
                            go (Just ( 0, False )) rest

                        ( False, Nothing ) ->
                            go Nothing rest

                        ( False, Just ( n, flagged ) ) ->
                            go (Just ( n + 1, flagged || mark p at == Just (Flagged SkippedPassage) )) rest
    in
    go Nothing (fromRecall sel)


{-| A word inside an omission or skipped passage, up to where the reciter resumed.
-}
missing : Progress -> Location -> Bool
missing p at =
    let
        resumed from =
            Set.toList p.recited |> List.any (\k -> k >= key from && k <= key at)
    in
    not (Set.member (key at) p.hints)
        && List.any
            (\( loc, c ) -> Tilawa.slip c == Missing && key loc <= key at && not (resumed loc))
            (Dict.values p.marks)


{-| A word the reciter said right after a mistake on it.
-}
corrected : Progress -> Location -> Bool
corrected p at =
    Set.member (key at) p.corrected


{-| The word Tilawa follows the reciter on, while the take is live. On a
repeat it marks a word that already shows.
-}
following : Progress -> Maybe Location
following p =
    case p.phase of
        Live ->
            Maybe.map sayingAt p.saying

        Settled ->
            Nothing


shownCount : Selection -> Progress -> Int
shownCount sel p =
    fromRecall sel |> List.filter (\( _, at ) -> shown sel p at) |> List.length


mark : Progress -> Location -> Maybe Correction
mark p at =
    Dict.values p.marks
        |> List.filter (\( loc, _ ) -> loc == at)
        |> List.head
        |> Maybe.map Tuple.second


mistaken : Progress -> Location -> Bool
mistaken p at =
    mark p at /= Nothing


{-| Marks in reading order.
-}
marked : Progress -> List ( Location, Correction )
marked p =
    Dict.values p.marks |> List.sortBy (Tuple.first >> key)


details : Progress -> Maybe ( Location, Correction )
details p =
    p.expanded |> Maybe.andThen (\at -> mark p at |> Maybe.map (Tuple.pair at))


{-| Opens a correction. A wrong or missing word is revealed by opening it.
-}
inspect : Location -> Progress -> Progress
inspect at p =
    let
        reveals =
            case mark p at |> Maybe.map Tilawa.slip of
                Just Wrong ->
                    True

                Just Missing ->
                    True

                Just Extra ->
                    False

                Just Sound ->
                    False

                Nothing ->
                    False
    in
    { p
        | hints =
            if reveals then
                Set.insert (key at) p.hints

            else
                p.hints
        , expanded =
            if p.expanded /= Just at && mistaken p at then
                Just at

            else
                Nothing
    }


{-| Words a hint can still reveal. A skip can be reported after a provisional
lock on its first word, so a missing word stays eligible even when recited.
-}
remaining : Selection -> Progress -> List ( Int, Location )
remaining sel p =
    fromRecall sel
        |> List.filter
            (\( _, at ) ->
                not (Set.member (key at) p.hints)
                    && ((not (said p at) && not (mistaken p at))
                            || (Maybe.map Tilawa.slip (mark p at) == Just Missing)
                       )
            )


reveal : Selection -> Hint -> Progress -> Maybe Progress
reveal sel hint p =
    case remaining sel p of
        [] ->
            Nothing

        (( line, first ) :: _) as rest ->
            let
                within ( l, at ) =
                    case hint of
                        HintWord ->
                            at == first

                        HintLine ->
                            l == line

                        HintAyah ->
                            at.ayah == first.ayah

                revealed =
                    takeWhile within rest |> List.map (Tuple.second >> key)
            in
            Just { p | hints = Set.union p.hints (Set.fromList revealed) }


takeWhile : (a -> Bool) -> List a -> List a
takeWhile keep list =
    case list of
        [] ->
            []

        x :: rest ->
            if keep x then
                x :: takeWhile keep rest

            else
                []


{-| A relocation skips words: only the locked run itself counts as recited,
and the word it ends in is still being said.
-}
follow : Selection -> Float -> Tilawa.Candidate -> Progress -> Progress
follow sel now hit p =
    let
        run =
            sel.words
                |> List.map (Tuple.second >> key)
                |> List.filter (\k -> k >= key hit.spanStart && k < key hit.word && k >= key sel.recall)

        -- Going back into a skipped passage restarts the recitation there: what
        -- was said past the skip has to be said again, in order.
        kept =
            case frontier sel p of
                Just end ->
                    if key hit.spanStart < key end then
                        Set.filter (\k -> k < key end) p.recited

                    else
                        p.recited

                Nothing ->
                    p.recited
    in
    { p
        | recited = Set.union kept (Set.fromList run)
        , saying =
            case p.saying of
                Just saying ->
                    if sayingAt saying == hit.word then
                        Just saying

                    else
                        Just (Started hit.word now)

                Nothing ->
                    Just (Started hit.word now)
    }


ripen : Float -> Progress -> Progress
ripen now p =
    case p.saying of
        Just (Started at since) ->
            if now - since >= dwell then
                { p | saying = Just (Ripe at) }

            else
                p

        Just (Ripe _) ->
            p

        Nothing ->
            p


settle : Progress -> Progress
settle p =
    { p
        | recited =
            case p.saying of
                Just saying ->
                    Set.insert (key (sayingAt saying)) p.recited

                Nothing ->
                    p.recited
        , saying = Nothing
        , suspected = Dict.empty
        , phase = Settled
    }


check : Selection -> Verdict -> Progress -> Progress
check sel verdict p =
    let
        c =
            Tilawa.correction verdict

        kind =
            Tilawa.slip c

        ours =
            key verdict.location >= key sel.recall && inSelection sel verdict.location

        doubted =
            verdict.state == Suspected && not verdict.due && (kind == Wrong || kind == Extra)

        -- Use Tilawa's checker threshold, never its position score. A due
        -- omission remains eligible for hints while the reader catches up.
        visible =
            case verdict.state of
                Confirmed ->
                    verdict.confidence >= 0.6

                Suspected ->
                    verdict.due

                Resolved ->
                    False

                Uncertain ->
                    False

        marks =
            if visible && ours then
                Dict.insert verdict.id ( verdict.location, c ) p.marks

            else
                Dict.remove verdict.id p.marks

        next =
            { p
                | suspected =
                    if doubted then
                        Dict.insert verdict.id verdict.location p.suspected

                    else
                        Dict.remove verdict.id p.suspected
                , corrected =
                    if verdict.state == Resolved && ours && kind /= Sound then
                        Set.insert (key verdict.location) p.corrected

                    else
                        p.corrected
                , marks = marks
            }
    in
    { next
        | expanded =
            next.expanded
                |> Maybe.andThen
                    (\at ->
                        if mistaken next at then
                            Just at

                        else
                            Nothing
                    )
    }


{-| One Tilawa or microphone event. `now` is in milliseconds.
-}
receive : Selection -> Float -> Event -> ( Take, Progress ) -> ( Take, Progress )
receive sel now event ( take, p ) =
    case ( take, event ) of
        ( Preparing, Tilawa.Loading ) ->
            ( LoadingModels, p )

        ( LoadingModels, Tilawa.Starting ) ->
            ( Preparing, p )

        ( Preparing, Tilawa.Listening ) ->
            ( Listening now Waiting Starting, p )

        ( Listening start tracking meter, Tilawa.Level rms ) ->
            -- Microphone levels arrive steadily, so they time the dwell.
            ( Listening start tracking (sample rms now meter), ripen now p )

        ( _, Tilawa.Level _ ) ->
            ( take, p )

        ( Finishing _, Tilawa.Loading ) ->
            ( take, p )

        ( Finishing _, Tilawa.Starting ) ->
            ( take, p )

        ( Finishing _, Tilawa.Listening ) ->
            ( take, p )

        ( _, Tilawa.Finished ) ->
            ( Review, settle p )

        ( _, Tilawa.Denied ) ->
            ( Denied, p )

        ( _, Tilawa.Failed ) ->
            ( Failed, p )

        ( Listening started _ meter, Tilawa.Position position ) ->
            let
                ( place, followed ) =
                    locate sel now position p

                delay =
                    max 0 (now - started - position.audioMs)
            in
            ( Listening started (Update place delay) meter, withdraw position.withdrawn followed |> ripen now )

        ( Finishing _, Tilawa.Position position ) ->
            ( take, withdraw position.withdrawn (Tuple.second (locate sel now position p)) |> ripen now )

        ( Listening _ _ _, Tilawa.Checker verdict ) ->
            ( take, check sel verdict p )

        ( Finishing _, Tilawa.Checker verdict ) ->
            ( take, check sel verdict p )

        ( _, Tilawa.Position _ ) ->
            ( take, p )

        ( _, Tilawa.Checker _ ) ->
            ( take, p )

        ( _, Tilawa.Other ) ->
            ( take, p )

        -- Lifecycle events out of order mean the session broke.
        ( _, Tilawa.Loading ) ->
            ( Failed, p )

        ( _, Tilawa.Starting ) ->
            ( Failed, p )

        ( _, Tilawa.Listening ) ->
            ( Failed, p )


locate : Selection -> Float -> { a | state : Lock, observed : List Tilawa.Candidate } -> Progress -> ( Place, Progress )
locate sel now { state, observed } p =
    case ( state, observed ) of
        ( Locked, hit :: _ ) ->
            if inSelection sel hit.word then
                ( Following, follow sel now hit p )

            else
                ( Elsewhere hit.word, p )

        ( Locked, [] ) ->
            ( Finding, p )

        ( Tilawa.Ambiguous, _ ) ->
            ( Ambiguous, p )

        ( Searching, _ ) ->
            ( Finding, p )


withdraw : List Location -> Progress -> Progress
withdraw withdrawn p =
    { p
        | recited = Set.diff p.recited (Set.fromList (List.map key withdrawn))
        , saying =
            p.saying
                |> Maybe.andThen
                    (\saying ->
                        if List.member (sayingAt saying) withdrawn then
                            Nothing

                        else
                            Just saying
                    )
    }
