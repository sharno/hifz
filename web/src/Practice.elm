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
    , inSelection
    , inspect
    , liveMark
    , mark
    , marked
    , missing
    , mistaken
    , newSelection
    , passage
    , reached
    , receive
    , remaining
    , resume
    , reveal
    , selectFrom
    , settled
    , shown
    , shownCount
    , startWord
    )

{-| A recitation take: its lifecycle and what the reader has revealed. The
rules match the native apps' shared Rust core.
-}

import Book exposing (Key, Location, key)
import Dict exposing (Dict)
import Set exposing (Set)
import Tilawa exposing (Check(..), Correction(..), Event, Lock(..), Mistake(..), Slip(..), Verdict)



-- SELECTION


{-| The ayahs of one surah on a page that a take recites, from where the
reader starts to the page's end. A take always starts at an ayah's first word:
Tilawa is told where an ayah starts, and the page shows the same start.
-}
type alias Selection =
    { surah : Int
    , first : Int
    , last : Int

    -- (line, word) in reading order.
    , words : List ( Int, Location )
    , members : Set Key
    }


type alias Verse =
    { surah : Int, ayah : Int }


{-| The selection from `from` to the page's end.
-}
selectFrom : List ( Int, Location ) -> Verse -> Maybe Selection
selectFrom all from =
    let
        words =
            List.filter (\( _, at ) -> at.surah == from.surah && at.ayah >= from.ayah) all
    in
    Maybe.map2
        (\( _, first ) ( _, last ) ->
            { surah = from.surah
            , first = first.ayah
            , last = last.ayah
            , words = words
            , members = Set.fromList (List.map (Tuple.second >> key) words)
            }
        )
        (List.head words)
        (List.head (List.reverse words))


{-| Where the selection starts: the first word recited from memory.
-}
startWord : Selection -> Maybe Location
startWord sel =
    List.head sel.words |> Maybe.map Tuple.second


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
                selectFrom words verse
            )


inSelection : Selection -> Location -> Bool
inSelection sel at =
    Set.member (key at) sel.members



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
      -- Start over at this ayah.
    | Restart { surah : Int, ayah : Int }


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
    { -- Which take of the page this is, from 0. Tilawa numbers its verdicts
      -- per take, so marks kept from an earlier take are keyed apart from new ones.
      take : Int

    -- Words shown when an earlier take of this page ended. They stay shown.
    , kept : Set Key

    -- Words said and moved past.
    , recited : Set Key
    , saying : Maybe Saying

    -- Open wrong- and extra-word suspicions. Their words wait for Tilawa's verdict.
    , suspected : Dict String Location

    -- Words the reciter corrected on their own.
    , corrected : Set Key
    , hints : Set Key
    , marks : Dict ( Int, String ) ( Location, Correction )

    -- The key of the newest mark. It names nothing once that mark is withdrawn.
    , newest : Maybe ( Int, String )
    , expanded : Maybe Location
    , phase : Phase
    }


emptyProgress : Progress
emptyProgress =
    { take = 0
    , kept = Set.empty
    , recited = Set.empty
    , saying = Nothing
    , suspected = Dict.empty
    , corrected = Set.empty
    , hints = Set.empty
    , marks = Dict.empty
    , newest = Nothing
    , expanded = Nothing
    , phase = Live
    }


{-| Whether the page shows this word as recited. While live, the page fills
in reading order: words recited after a skipped passage stay hidden. They
show if the reciter stops there, and are dropped if they go back.
-}
shown : Selection -> Progress -> Location -> Bool
shown sel p at =
    Set.member (key at) p.kept || reached sel p at


{-| Whether this take shows the word: the reciter said it now, not in an
earlier take.
-}
reached : Selection -> Progress -> Location -> Bool
reached sel p at =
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


{-| The take ended, and its words show as they were heard.
-}
settled : Progress -> Bool
settled p =
    p.phase == Settled


{-| The progress a new take of this page starts from. What already shows
stays shown, with its marks, and the take continues with what is left. A page
with nothing left starts over.
-}
resume : Selection -> Progress -> Progress
resume sel p =
    if p == emptyProgress || List.isEmpty (remaining sel p) then
        emptyProgress

    else
        { emptyProgress
            | take = p.take + 1
            , kept =
                sel.words
                    |> List.filter (\( _, at ) -> shown sel p at)
                    |> List.map (Tuple.second >> key)
                    |> Set.fromList
            , corrected = p.corrected
            , hints = p.hints
            , marks = p.marks
        }


{-| The ayahs to listen for: from the first word left to the selection's end.
-}
passage : Selection -> Progress -> { surah : Int, first : Int, last : Int }
passage sel p =
    { surah = sel.surah
    , first =
        remaining sel p
            |> List.head
            |> Maybe.map (\( _, at ) -> at.ayah)
            |> Maybe.withDefault sel.first
    , last = sel.last
    }


{-| The first recited word after a skip, if any. A skip is a run of two or more
unsaid words, or one Tilawa reported. Tilawa takes a few words to report
one, and a single missed word is outlined instead of holding the page.
-}
frontier : Selection -> Progress -> Maybe Location
frontier sel p =
    let
        heard at =
            said p at || Set.member (key at) p.hints || Set.member (key at) p.kept

        -- The unsaid run since the last said word: its length, and whether Tilawa
        -- flagged it. Nothing until the first said word, where the reciter began.
        go run words =
            case words of
                [] ->
                    Nothing

                ( _, at ) :: rest ->
                    case ( heard at, run ) of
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
    go Nothing sel.words


{-| A word inside an omission or skipped passage, up to where the reciter resumed.
-}
missing : Progress -> Location -> Bool
missing p at =
    let
        resumed from =
            Set.toList (Set.union p.recited p.kept) |> List.any (\k -> k >= key from && k <= key at)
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
    sel.words |> List.filter (\( _, at ) -> shown sel p at) |> List.length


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


{-| The mark to report while the take is live: an open skipped passage,
which the reciter must go back to, else the newest mark while the reciter is
still near it. An older mark stays on the page, not here.
-}
liveMark : Progress -> Maybe ( Location, Correction )
liveMark p =
    let
        skipped =
            Dict.values p.marks |> List.filter (\( _, c ) -> c == Flagged SkippedPassage) |> List.head

        newest =
            p.newest
                |> Maybe.andThen (\k -> Dict.get k p.marks)
                |> Maybe.andThen
                    (\( at, c ) ->
                        if near p at then
                            Just ( at, c )

                        else
                            Nothing
                    )
    in
    case skipped of
        Just found ->
            Just found

        Nothing ->
            newest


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
    sel.words
        |> List.filter
            (\( _, at ) ->
                not (Set.member (key at) p.hints)
                    && not (Set.member (key at) p.kept)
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
                |> List.filter (\k -> k >= key hit.spanStart && k < key hit.word)

        -- Tilawa never takes back a pronunciation mark, so one clears when
        -- Tilawa follows the reciter onto its word again. Saying it wrong again
        -- brings a new mark. Reading on covers the words after the last one
        -- followed; a move back or a first lock covers its run.
        readingOn =
            p.saying
                |> Maybe.map sayingAt
                |> Maybe.andThen
                    (\was ->
                        if key was <= key hit.word then
                            Just was

                        else
                            Nothing
                    )

        reheard at =
            case readingOn of
                Just was ->
                    key was < key at && key at <= key hit.word

                Nothing ->
                    key hit.spanStart <= key at && key at <= key hit.word

        unmarked =
            { p | marks = Dict.filter (\_ ( at, c ) -> Tilawa.slip c /= Sound || not (reheard at)) p.marks }

        -- Going back into a skipped passage restarts the recitation there: what
        -- was said past the skip has to be said again, in order.
        stillRecited =
            case frontier sel p of
                Just end ->
                    if key hit.spanStart < key end then
                        Set.filter (\k -> k < key end) p.recited

                    else
                        p.recited

                Nothing ->
                    p.recited
    in
    { unmarked
        | recited = Set.union stillRecited (Set.fromList run)
        , expanded =
            unmarked.expanded
                |> Maybe.andThen
                    (\at ->
                        if mistaken unmarked at then
                            Just at

                        else
                            Nothing
                    )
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
            inSelection sel verdict.location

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

        markKey =
            ( p.take, verdict.id )

        marks =
            if visible && ours then
                Dict.insert markKey ( verdict.location, c ) p.marks

            else
                Dict.remove markKey p.marks

        -- An update to a shown mark keeps its age.
        newest =
            if visible && ours && not (Dict.member markKey p.marks) then
                Just markKey

            else
                p.newest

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
                , newest = newest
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
                -- Withdrawn words go first: they are where Tilawa was before it
                -- moved to where the reciter started, not where the reciter is.
                ( place, followed ) =
                    locate sel now position (withdraw position.withdrawn p)

                delay =
                    max 0 (now - started - position.audioMs)
            in
            ( Listening started (Update place delay) meter, ripen now followed )

        ( Finishing _, Tilawa.Position position ) ->
            ( take, Tuple.second (locate sel now position (withdraw position.withdrawn p)) |> ripen now )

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
            if not (inSelection sel hit.word) then
                ( Elsewhere hit.word, p )

            else if near p hit.word then
                ( Following, follow sel now hit p )

            else
                ( Following, p )

        ( Locked, [] ) ->
            ( Finding, p )

        ( Tilawa.Ambiguous, _ ) ->
            ( Ambiguous, p )

        ( Searching, _ ) ->
            ( Finding, p )


{-| Whether a lock on `at` stays with the reciter: once Tilawa follows them,
it may move within the ayah they are on and the ones either side. A farther
lock is a look-alike elsewhere in the passage, so it is ignored.
-}
near : Progress -> Location -> Bool
near p at =
    case p.saying of
        Just saying ->
            abs ((sayingAt saying).ayah - at.ayah) <= 1

        Nothing ->
            True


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
