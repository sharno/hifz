port module Main exposing (main)

{-| Hifz for the browser. The host (main.ts) loads and measures pages, runs
Tilawa and the microphone, and reports events through ports.
-}

import Book exposing (Chapter, Location, Section, key)
import Browser
import Browser.Dom
import Browser.Events
import Dict exposing (Dict)
import Html exposing (Html, button, div, input, span, text)
import Html.Attributes as A
import Html.Events as E
import Html.Keyed as Keyed
import I18n exposing (Language(..), pick)
import Json.Decode as D exposing (Decoder)
import Ornaments exposing (Ornaments, PageStyle)
import Practice exposing (AfterStop(..), Display(..), Hint(..), Meter(..), Place(..), Progress, Take(..), Tracking(..))
import Process
import Sheet exposing (PageData, Sheet, Target(..))
import Task
import Tilawa exposing (Correction(..), Mistake(..), Slip(..))



-- PORTS


port wantPage : Int -> Cmd msg


port bookmark : { page : Int, surah : Int, ayah : Int } -> Cmd msg


port begin : { surah : Int, first : Int, last : Int } -> Cmd msg


port stop : () -> Cmd msg


port openSettings : () -> Cmd msg


port pageLoaded : (D.Value -> msg) -> Sub msg


port pageFailed : (Int -> msg) -> Sub msg


port recitation : (D.Value -> msg) -> Sub msg


port languageChanged : (String -> msg) -> Sub msg


port pageStyleChanged : (String -> msg) -> Sub msg


port updateReady : (Bool -> msg) -> Sub msg


port files : (D.Value -> msg) -> Sub msg


port find : (() -> msg) -> Sub msg


port install : () -> Cmd msg


port dismissInstall : () -> Cmd msg


{-| "prompt", "ios" or "none".
-}
port installOffer : (String -> msg) -> Sub msg



-- MODEL


type Screen
    = Reader
    | Picker
    | LoadingPage Int (Maybe Verse) Opened


{-| What happens once a page opens: a turn mid-take keeps listening there.
-}
type Opened
    = JustOpen
    | KeepListening


type alias Verse =
    { surah : Int, ayah : Int }


{-| A page's practice, kept while the reader is on another page.
-}
type alias Kept =
    { start : Verse, progress : Progress }


ayahOf : Location -> Verse
ayahOf at =
    { surah = at.surah, ayah = at.ayah }


type Tab
    = Surahs
    | Juz
    | Rub


{-| The page strip under the finger. Turning and returning animate, then settle to Idle.
-}
type Swipe
    = Idle
      -- The neighboring page is still downloading. The current page follows the finger.
    | Fetching Float
      -- Offset, page width and the neighboring page.
    | Dragging Float Float Sheet
    | Returning Sheet
    | Turning Float Sheet


type Press
    = Released
    | Pressed Gesture


type alias Gesture =
    { id : Int
    , x : Float
    , y : Float
    , dx : Float
    , dy : Float
    , width : Float
    , target : Maybe Target

    -- A long press already acted. Its release does nothing.
    , held : Bool
    }


{-| Recitation files the browser downloads in the background.
-}
type Files
    = NotStarted
    | Downloading Float
    | FilesReady


{-| An offer to add Hifz to the home screen. The host makes it only to
returning visitors who haven't installed or dismissed it.
-}
type InstallOffer
    = NoOffer
      -- The browser installs Hifz itself.
    | BrowserPrompt
      -- iOS installs only through Share → Add to Home Screen.
    | HomeScreenSteps


installOfferFrom : String -> Maybe InstallOffer
installOfferFrom value =
    case value of
        "prompt" ->
            Just BrowserPrompt

        "ios" ->
            Just HomeScreenSteps

        "none" ->
            Just NoOffer

        _ ->
            Nothing


type alias Viewport =
    { width : Float, height : Float }


type alias App =
    { language : Language
    , chapters : List Chapter
    , sections : List Section
    , tab : Tab
    , query : String
    , pages : Dict Int PageData
    , sheet : Sheet
    , swipe : Swipe
    , press : Press
    , presses : Int
    , screen : Screen
    , take : Take
    , progress : Progress

    -- The practice on pages other than the open one, since the app started.
    -- Turning back to a page shows what was revealed and marked there.
    , sessions : Dict Int Kept
    , display : Display
    , updateReady : Bool
    , files : Files
    , installOffer : InstallOffer
    , viewport : Viewport
    , ornaments : Ornaments

    -- `Nothing` follows the window: full pages on tablets, compact on phones.
    , pageStyle : Maybe PageStyle
    }


type Model
    = Running App
    | Broken String


type alias Flags =
    { language : String
    , page : PageData
    , verse : Verse
    , chapters : List Chapter
    , sections : List Section
    , viewport : Viewport
    , ornaments : Ornaments
    , pageStyle : Maybe PageStyle
    }


flagsDecoder : Decoder Flags
flagsDecoder =
    D.map8 Flags
        (D.field "language" D.string)
        (D.field "page" Sheet.pageDataDecoder)
        (D.field "verse" (D.map2 Verse (D.field "surah" D.int) (D.field "ayah" D.int)))
        (D.field "chapters" (D.list Book.chapterDecoder))
        (D.field "sections" (D.list Book.sectionDecoder))
        (D.field "viewport" (D.map2 Viewport (D.field "width" D.float) (D.field "height" D.float)))
        (D.field "ornaments" Ornaments.decoder)
        (D.field "pageStyle" (D.nullable D.string) |> D.map (Maybe.andThen Ornaments.styleFromCode))


init : D.Value -> ( Model, Cmd Msg )
init value =
    case D.decodeValue flagsDecoder value of
        Err error ->
            ( Broken (D.errorToString error), Cmd.none )

        Ok flags ->
            case Sheet.build flags.page (Just flags.verse) of
                Nothing ->
                    ( Broken "Empty page", Cmd.none )

                Just sheet ->
                    ( Running
                        { language = I18n.fromCode flags.language
                        , chapters = flags.chapters
                        , sections = flags.sections
                        , tab = Surahs
                        , query = ""
                        , pages = Dict.singleton flags.page.number flags.page
                        , sheet = sheet
                        , swipe = Idle
                        , press = Released
                        , presses = 0
                        , screen = Picker
                        , take = Ready
                        , progress = Practice.emptyProgress
                        , sessions = Dict.empty
                        , display = Read
                        , updateReady = False
                        , files = NotStarted
                        , installOffer = NoOffer
                        , viewport = flags.viewport
                        , ornaments = flags.ornaments
                        , pageStyle = flags.pageStyle
                        }
                    , Cmd.none
                    )



-- UPDATE


type Msg
    = PageLoaded D.Value
    | PageFailed Int
    | Recitation D.Value
    | LanguageChanged String
    | PageStyleChanged String
    | UpdateReady Bool
    | FilesChanged D.Value
    | InstallOffered String
    | Install
    | DismissInstall
    | Resized Float Float
    | Key KeyPress
    | Find
    | ShowPicker
    | Resume
    | Open Int (Maybe Verse)
    | SetTab Tab
    | Query String
    | ClearQuery
    | SubmitQuery
    | Settings
    | TurnTo Int
    | Recite
    | Reveal Hint
    | Toggle
    | Inspect Location
    | CloseCorrection
    | Retry Location
    | Down Gesture
    | Move Float Float
    | Up Bool
    | Held Int
    | Settled
    | Focused


update : Msg -> Model -> ( Model, Cmd Msg )
update msg model =
    case model of
        Broken _ ->
            ( model, Cmd.none )

        Running app ->
            step msg app |> Tuple.mapFirst Running


step : Msg -> App -> ( App, Cmd Msg )
step msg app =
    case msg of
        PageLoaded value ->
            case D.decodeValue Sheet.pageDataDecoder value of
                Ok data ->
                    let
                        stored =
                            { app | pages = Dict.insert data.number data app.pages }
                    in
                    case stored.screen of
                        LoadingPage n verse then_ ->
                            if n == data.number then
                                opening then_ n verse stored

                            else
                                ( stored, Cmd.none )

                        Reader ->
                            ( stored, Cmd.none )

                        Picker ->
                            ( stored, Cmd.none )

                Err _ ->
                    ( app, Cmd.none )

        PageFailed n ->
            case app.screen of
                LoadingPage waiting _ _ ->
                    if waiting == n then
                        ( { app | screen = Picker, swipe = Idle }, Cmd.none )

                    else
                        ( app, Cmd.none )

                Reader ->
                    ( app, Cmd.none )

                Picker ->
                    ( app, Cmd.none )

        Recitation value ->
            case D.decodeValue recitationDecoder value of
                Ok ( now, event ) ->
                    deliver now event app

                Err _ ->
                    ( app, Cmd.none )

        LanguageChanged value ->
            ( { app | language = I18n.fromCode value }, Cmd.none )

        PageStyleChanged value ->
            ( { app | pageStyle = Ornaments.styleFromCode value }, Cmd.none )

        UpdateReady ready ->
            ( { app | updateReady = ready }, Cmd.none )

        FilesChanged value ->
            ( { app | files = D.decodeValue filesDecoder value |> Result.withDefault app.files }, Cmd.none )

        Resized width height ->
            ( { app | viewport = { width = width, height = height } }, Cmd.none )

        Key press ->
            shortcut press app

        Find ->
            if Practice.active app.take then
                ( app, Cmd.none )

            else
                ( { app | screen = Picker, swipe = Idle }, focus "query" )

        ShowPicker ->
            ( { app | screen = Picker, swipe = Idle }, Cmd.none )

        Resume ->
            ( { app | screen = Reader, query = "" }, Cmd.none )

        Open page verse ->
            open page verse app

        SetTab tab ->
            ( { app | tab = tab }, Cmd.none )

        Query value ->
            ( { app | query = value }, Cmd.none )

        ClearQuery ->
            ( { app | query = "" }, focus "query" )

        SubmitQuery ->
            case pageNumber (normalize app.query) of
                Just page ->
                    open page Nothing app |> withCmd (blur "query")

                Nothing ->
                    ( app, blur "query" )

        Settings ->
            ( app, openSettings () )

        InstallOffered value ->
            ( { app | installOffer = installOfferFrom value |> Maybe.withDefault app.installOffer }, Cmd.none )

        Install ->
            ( { app | installOffer = NoOffer }, install () )

        DismissInstall ->
            ( { app | installOffer = NoOffer }, dismissInstall () )

        TurnTo page ->
            if page >= 1 && page <= 604 then
                finish (turnAction page app.take) app

            else
                ( app, Cmd.none )

        Recite ->
            recite app

        Reveal hint ->
            case Practice.reveal app.sheet.selection hint app.progress of
                Just progress ->
                    ( { app | progress = progress, display = Recall }, Cmd.none )

                Nothing ->
                    ( app, Cmd.none )

        Toggle ->
            ( { app
                | display =
                    case app.display of
                        Read ->
                            Recall

                        Recall ->
                            Read
              }
            , Cmd.none
            )

        Inspect at ->
            ( { app | progress = Practice.inspect at app.progress }, Cmd.none )

        CloseCorrection ->
            let
                progress =
                    app.progress
            in
            ( { app | progress = { progress | expanded = Nothing } }, Cmd.none )

        Retry at ->
            finish (Restart (ayahOf at)) app

        Down gesture ->
            let
                id =
                    app.presses + 1
            in
            if isFinishing app.take then
                ( app, Cmd.none )

            else
                ( { app | press = Pressed { gesture | id = id }, presses = id, swipe = Idle }
                , Process.sleep 500 |> Task.perform (\_ -> Held id)
                )

        Move x y ->
            case app.press of
                Pressed gesture ->
                    drag { gesture | dx = x - gesture.x, dy = y - gesture.y } app

                Released ->
                    ( app, Cmd.none )

        Up cancelled ->
            case app.press of
                Pressed gesture ->
                    release cancelled gesture { app | press = Released }

                Released ->
                    ( app, Cmd.none )

        Held id ->
            case app.press of
                Pressed gesture ->
                    case gesture.target of
                        Just (OnWord _ at) ->
                            if gesture.id == id && abs gesture.dx < 10 && abs gesture.dy < 10 && not gesture.held then
                                finish (Restart (ayahOf at)) { app | press = Pressed { gesture | held = True }, swipe = Idle }

                            else
                                ( app, Cmd.none )

                        Just (OnLine _) ->
                            ( app, Cmd.none )

                        Nothing ->
                            ( app, Cmd.none )

                Released ->
                    ( app, Cmd.none )

        Settled ->
            case app.swipe of
                Returning _ ->
                    ( { app | swipe = Idle }, Cmd.none )

                Turning _ _ ->
                    ( { app | swipe = Idle }, Cmd.none )

                Idle ->
                    ( app, Cmd.none )

                Fetching _ ->
                    ( app, Cmd.none )

                Dragging _ _ _ ->
                    ( app, Cmd.none )

        Focused ->
            ( app, Cmd.none )


withCmd : Cmd Msg -> ( App, Cmd Msg ) -> ( App, Cmd Msg )
withCmd extra ( app, cmd ) =
    ( app, Cmd.batch [ cmd, extra ] )


focus : String -> Cmd Msg
focus id =
    Browser.Dom.focus id |> Task.attempt (\_ -> Focused)


blur : String -> Cmd Msg
blur id =
    Browser.Dom.blur id |> Task.attempt (\_ -> Focused)


isFinishing : Take -> Bool
isFinishing take =
    case take of
        Finishing _ ->
            True

        Ready ->
            False

        Preparing ->
            False

        LoadingModels ->
            False

        Listening _ _ _ ->
            False

        Review ->
            False

        Denied ->
            False

        Failed ->
            False


open : Int -> Maybe Verse -> App -> ( App, Cmd Msg )
open =
    opening JustOpen


opening : Opened -> Int -> Maybe Verse -> App -> ( App, Cmd Msg )
opening then_ page verse app =
    if Practice.active app.take || page < 1 || page > 604 then
        ( app, Cmd.none )

    else
        case Dict.get page app.pages of
            Nothing ->
                ( { app | screen = LoadingPage page verse then_, swipe = Idle }, wantPage page )

            Just data ->
                let
                    current =
                        app.sheet.selection

                    sessions =
                        if app.progress == Practice.emptyProgress then
                            app.sessions

                        else
                            Dict.insert app.sheet.data.number
                                { start = { surah = current.surah, ayah = current.first }, progress = app.progress }
                                app.sessions

                    -- A page picked with a verse starts over there.
                    kept =
                        case verse of
                            Just _ ->
                                Nothing

                            Nothing ->
                                Dict.get page sessions

                    -- Reuse the page under the finger, keeping the departing page until the slide ends.
                    placed =
                        case app.swipe of
                            Dragging _ width next ->
                                if verse == Nothing && next.data.number == page then
                                    Just { app | sheet = next, swipe = Turning (turnEnd width app.sheet next) app.sheet }

                                else
                                    Nothing

                            Idle ->
                                Nothing

                            Fetching _ ->
                                Nothing

                            Returning _ ->
                                Nothing

                            Turning _ _ ->
                                Nothing

                    replaced =
                        case placed of
                            Just turned ->
                                Just turned

                            Nothing ->
                                Sheet.build data
                                    (case kept of
                                        Just k ->
                                            Just k.start

                                        Nothing ->
                                            verse
                                    )
                                    |> Maybe.map (\sheet -> { app | sheet = sheet, swipe = Idle })
                in
                case replaced of
                    Just next ->
                        let
                            progress =
                                Maybe.map .progress kept |> Maybe.withDefault Practice.emptyProgress

                            ( saved, bookmarked ) =
                                save
                                    { next
                                        | screen = Reader
                                        , query = ""
                                        , progress = progress
                                        , sessions = Dict.remove page sessions
                                        , take =
                                            if Practice.settled progress then
                                                Review

                                            else
                                                Ready
                                    }
                        in
                        case then_ of
                            JustOpen ->
                                ( saved, bookmarked )

                            -- Listening goes on, unless the page has nothing left to recite.
                            KeepListening ->
                                if List.isEmpty (Practice.remaining saved.sheet.selection saved.progress) then
                                    ( saved, bookmarked )

                                else
                                    start saved |> Tuple.mapSecond (\listen -> Cmd.batch [ bookmarked, listen ])

                    Nothing ->
                        ( { app | take = Failed }, Cmd.none )


{-| Where the strip ends after a turn: one page width toward the departing page's side.
-}
turnEnd : Float -> Sheet -> Sheet -> Float
turnEnd width previous current =
    if previous.data.number > current.data.number then
        -width

    else
        width


save : App -> ( App, Cmd Msg )
save app =
    let
        sel =
            app.sheet.selection
    in
    ( app, bookmark { page = app.sheet.data.number, surah = sel.surah, ayah = sel.first } )


finish : AfterStop -> App -> ( App, Cmd Msg )
finish action app =
    case app.take of
        Preparing ->
            ( { app | take = Finishing action }, stop () )

        LoadingModels ->
            ( { app | take = Finishing action }, stop () )

        Listening _ _ _ ->
            ( { app | take = Finishing action }, stop () )

        Finishing _ ->
            ( app, Cmd.none )

        Ready ->
            afterStop action app

        Denied ->
            afterStop action app

        Failed ->
            afterStop action app

        Review ->
            afterStop action app


{-| Turning mid-take keeps listening on the next page; otherwise it only turns.
-}
turnAction : Int -> Take -> AfterStop
turnAction page take =
    case take of
        Preparing ->
            Continue page

        LoadingModels ->
            Continue page

        Listening _ _ _ ->
            Continue page

        Finishing _ ->
            Continue page

        Ready ->
            Practice.Turn page

        Denied ->
            Practice.Turn page

        Failed ->
            Practice.Turn page

        Review ->
            Practice.Turn page


afterStop : AfterStop -> App -> ( App, Cmd Msg )
afterStop action app =
    case action of
        ToReview ->
            ( app, Cmd.none )

        Practice.Turn page ->
            open page Nothing app

        Continue page ->
            opening KeepListening page Nothing app

        Restart from ->
            save
                { app
                    | sheet = Sheet.select from app.sheet
                    , take = Ready
                    , display = Recall
                    , progress = Practice.emptyProgress
                }


recite : App -> ( App, Cmd Msg )
recite app =
    case app.take of
        Preparing ->
            finish ToReview app

        LoadingModels ->
            finish ToReview app

        Listening _ _ _ ->
            finish ToReview app

        Finishing _ ->
            ( app, Cmd.none )

        Ready ->
            start app

        Denied ->
            start app

        Failed ->
            start app

        Review ->
            start app


start : App -> ( App, Cmd Msg )
start app =
    let
        sel =
            app.sheet.selection

        progress =
            Practice.resume sel app.progress
    in
    ( { app | display = Recall, progress = progress, take = Preparing }
    , begin (Practice.passage sel progress)
    )


deliver : Float -> Tilawa.Event -> App -> ( App, Cmd Msg )
deliver now event app =
    let
        ( take, progress ) =
            Practice.receive app.sheet.selection now event ( app.take, app.progress )

        next =
            { app | take = take, progress = progress }
    in
    case app.take of
        Finishing action ->
            if Practice.active take then
                ( next, Cmd.none )

            else
                afterStop action next

        Ready ->
            ( next, Cmd.none )

        Preparing ->
            ( next, Cmd.none )

        LoadingModels ->
            ( next, Cmd.none )

        Listening _ _ _ ->
            autoTurn next

        Review ->
            ( next, Cmd.none )

        Denied ->
            ( next, Cmd.none )

        Failed ->
            ( next, Cmd.none )


{-| A page turns once this take reaches its last word, mistakes or not.
-}
autoTurn : App -> ( App, Cmd Msg )
autoTurn app =
    let
        finished =
            Sheet.lastWord app.sheet
                |> Maybe.map (Practice.reached app.sheet.selection app.progress)
                |> Maybe.withDefault False
    in
    case app.take of
        Listening _ _ _ ->
            if finished then
                step (TurnTo (app.sheet.data.number + 1)) app

            else
                ( app, Cmd.none )

        Preparing ->
            ( app, Cmd.none )

        LoadingModels ->
            ( app, Cmd.none )

        Finishing _ ->
            ( app, Cmd.none )

        Ready ->
            ( app, Cmd.none )

        Review ->
            ( app, Cmd.none )

        Denied ->
            ( app, Cmd.none )

        Failed ->
            ( app, Cmd.none )


recitationDecoder : Decoder ( Float, Tilawa.Event )
recitationDecoder =
    D.map2 Tuple.pair (D.field "now" D.float) (D.field "event" Tilawa.eventDecoder)


filesDecoder : Decoder Files
filesDecoder =
    D.field "state" D.string
        |> D.andThen
            (\state ->
                case state of
                    "loading" ->
                        D.map Downloading (D.field "fraction" D.float)

                    "ready" ->
                        D.succeed FilesReady

                    "idle" ->
                        D.succeed NotStarted

                    _ ->
                        D.fail ("Unknown recitation files state " ++ state)
            )



-- GESTURES


neighbor : Int -> Float -> Float -> Maybe Int
neighbor page dx dy =
    if abs dx <= abs dy then
        Nothing

    else
        let
            target =
                if dx > 0 then
                    page + 1

                else
                    page - 1
        in
        if target >= 1 && target <= 604 then
            Just target

        else
            Nothing


drag : Gesture -> App -> ( App, Cmd Msg )
drag gesture app =
    let
        moved =
            { app | press = Pressed gesture }
    in
    if gesture.held || isFinishing app.take then
        ( moved, Cmd.none )

    else
        case neighbor app.sheet.data.number gesture.dx gesture.dy of
            Nothing ->
                ( { moved | swipe = Idle }, Cmd.none )

            Just page ->
                let
                    dx =
                        clamp -gesture.width gesture.width gesture.dx
                in
                case app.swipe of
                    Dragging _ _ next ->
                        if next.data.number == page then
                            ( { moved | swipe = Dragging dx gesture.width next }, Cmd.none )

                        else
                            preview page dx gesture moved

                    Fetching _ ->
                        preview page dx gesture moved

                    Idle ->
                        preview page dx gesture moved

                    Returning _ ->
                        preview page dx gesture moved

                    Turning _ _ ->
                        preview page dx gesture moved


preview : Int -> Float -> Gesture -> App -> ( App, Cmd Msg )
preview page dx gesture app =
    if abs gesture.dx < 6 then
        ( app, Cmd.none )

    else
        case Dict.get page app.pages |> Maybe.andThen (\data -> Sheet.build data (Dict.get page app.sessions |> Maybe.map .start)) of
            Just next ->
                ( { app | swipe = Dragging dx gesture.width next }, Cmd.none )

            Nothing ->
                -- The neighboring page can still be in flight on a slow connection.
                ( { app | swipe = Fetching dx }, wantPage page )


release : Bool -> Gesture -> App -> ( App, Cmd Msg )
release cancelled gesture app =
    let
        target =
            neighbor app.sheet.data.number gesture.dx gesture.dy
                |> Maybe.andThen
                    (\page ->
                        if not cancelled && abs gesture.dx >= 32 then
                            Just page

                        else
                            Nothing
                    )
    in
    if gesture.held || isFinishing app.take then
        ( { app | swipe = Idle }, Cmd.none )

    else
        case ( target, app.swipe ) of
            ( Just page, _ ) ->
                finish (turnAction page app.take) app

            ( Nothing, Dragging _ _ next ) ->
                ( { app | swipe = Returning next }, Cmd.none )

            ( Nothing, _ ) ->
                if not cancelled && abs gesture.dx < 10 && abs gesture.dy < 10 then
                    tap gesture.target { app | swipe = Idle }

                else
                    ( { app | swipe = Idle }, Cmd.none )


tap : Maybe Target -> App -> ( App, Cmd Msg )
tap target app =
    case target of
        Just (OnWord line at) ->
            if Practice.mistaken app.progress at then
                ( { app | progress = Practice.inspect at app.progress }, Cmd.none )

            else
                tapLine line app

        Just (OnLine line) ->
            tapLine line app

        Nothing ->
            ( app, Cmd.none )


tapLine : Int -> App -> ( App, Cmd Msg )
tapLine line app =
    if Practice.active app.take then
        ( app, Cmd.none )

    else
        case app.sheet.data.lines |> List.drop line |> List.head |> Maybe.andThen Sheet.lineSurah of
            Just ( surah, True ) ->
                case chapter app surah of
                    Just c ->
                        open c.page (Just { surah = surah, ayah = 1 }) app

                    Nothing ->
                        ( app, Cmd.none )

            Just ( surah, False ) ->
                if surah /= app.sheet.selection.surah then
                    open app.sheet.data.number (Just { surah = surah, ayah = 1 }) app

                else
                    ( app, Cmd.none )

            Nothing ->
                ( app, Cmd.none )


targetDecoder : Decoder (Maybe Target)
targetDecoder =
    let
        number =
            D.string |> D.andThen (\s -> String.toInt s |> Maybe.map D.succeed |> Maybe.withDefault (D.fail s))

        location =
            D.string
                |> D.andThen
                    (\s ->
                        case List.filterMap String.toInt (String.split ":" s) of
                            [ surah, ayah, word ] ->
                                D.succeed { surah = surah, ayah = ayah, word = word }

                            _ ->
                                D.fail s
                    )
    in
    D.oneOf
        [ D.map2 OnWord (D.at [ "target", "dataset", "line" ] number) (D.at [ "target", "dataset", "at" ] location) |> D.map Just
        , D.map OnLine (D.at [ "target", "dataset", "line" ] number) |> D.map Just
        , D.succeed Nothing
        ]


downDecoder : Decoder Msg
downDecoder =
    D.map5
        (\x y width target primary ->
            if primary then
                Down { id = 0, x = x, y = y, dx = 0, dy = 0, width = width, target = target, held = False }

            else
                Focused
        )
        (D.field "clientX" D.float)
        (D.field "clientY" D.float)
        (D.at [ "currentTarget", "clientWidth" ] D.float)
        targetDecoder
        (D.oneOf [ D.field "isPrimary" D.bool, D.succeed True ])


moveDecoder : Decoder Msg
moveDecoder =
    D.map2 Move (D.field "clientX" D.float) (D.field "clientY" D.float)



-- KEYS


type alias KeyPress =
    { key : String, repeat : Bool, typing : Bool }


keyDecoder : Decoder Msg
keyDecoder =
    D.map3 KeyPress
        (D.field "key" D.string)
        (D.oneOf [ D.field "repeat" D.bool, D.succeed False ])
        (D.oneOf [ D.at [ "target", "tagName" ] D.string |> D.map (\tag -> tag == "INPUT"), D.succeed False ])
        |> D.map Key


shortcut : KeyPress -> App -> ( App, Cmd Msg )
shortcut press app =
    case ( app.screen, press.key ) of
        ( Reader, "Escape" ) ->
            if Practice.active app.take then
                finish ToReview app

            else
                ( { app | screen = Picker, swipe = Idle }, Cmd.none )

        ( Picker, "Escape" ) ->
            if app.query /= "" then
                ( { app | query = "" }, blur "query" )

            else
                ( { app | screen = Reader, query = "" }, blur "query" )

        ( Reader, "ArrowLeft" ) ->
            step (TurnTo (app.sheet.data.number + 1)) app

        ( Reader, "PageDown" ) ->
            step (TurnTo (app.sheet.data.number + 1)) app

        ( Reader, "ArrowRight" ) ->
            step (TurnTo (app.sheet.data.number - 1)) app

        ( Reader, "PageUp" ) ->
            step (TurnTo (app.sheet.data.number - 1)) app

        ( Reader, key ) ->
            if press.repeat || press.typing then
                ( app, Cmd.none )

            else
                case key of
                    "w" ->
                        step (Reveal HintWord) app

                    "l" ->
                        step (Reveal HintLine) app

                    "a" ->
                        step (Reveal HintAyah) app

                    "h" ->
                        step Toggle app

                    " " ->
                        recite app

                    _ ->
                        ( app, Cmd.none )

        ( Picker, _ ) ->
            ( app, Cmd.none )

        ( LoadingPage _ _ _, _ ) ->
            ( app, Cmd.none )



-- STATUS


chapter : App -> Int -> Maybe Chapter
chapter app surah =
    app.chapters |> List.filter (\c -> c.number == surah) |> List.head


chapterName : Language -> Chapter -> String
chapterName language c =
    pick language c.name c.arabic


following : Take -> Bool
following take =
    case take of
        Listening _ (Update Following _) _ ->
            True

        Listening _ (Update Finding _) _ ->
            False

        Listening _ (Update Ambiguous _) _ ->
            False

        Listening _ (Update (Elsewhere _) _) _ ->
            False

        Listening _ Waiting _ ->
            False

        Ready ->
            False

        Preparing ->
            False

        LoadingModels ->
            False

        Finishing _ ->
            False

        Review ->
            False

        Denied ->
            False

        Failed ->
            False


visibleCorrection : App -> Maybe ( Location, Correction )
visibleCorrection app =
    if following app.take then
        Practice.liveMark app.progress

    else if app.take == Review then
        -- The review reads from the top, like the retry.
        List.head (Practice.marked app.progress)

    else
        Nothing


{-| Tilawa is following, and the reciter has been silent for a while.
-}
stuck : App -> Bool
stuck app =
    case app.take of
        Listening _ (Update Following _) Silent ->
            not (List.isEmpty (Practice.remaining app.sheet.selection app.progress))

        Listening _ _ _ ->
            False

        Ready ->
            False

        Preparing ->
            False

        LoadingModels ->
            False

        Finishing _ ->
            False

        Review ->
            False

        Denied ->
            False

        Failed ->
            False


{-| Where to restart after a take with wrong or missing words.
-}
retry : App -> Maybe Location
retry app =
    if app.take /= Review then
        Nothing

    else
        Practice.marked app.progress
            |> List.filter (\( _, c ) -> Tilawa.slip c == Wrong || Tilawa.slip c == Missing)
            |> List.head
            |> Maybe.map (\( at, _ ) -> { at | word = 1 })


type Tone
    = Calm
    | Good
    | Warn
    | Bad


status : App -> ( String, String, Tone )
status app =
    let
        sel =
            app.sheet.selection
    in
    case app.take of
        Preparing ->
            ( "Starting microphone…", "جارٍ تشغيل الميكروفون…", Calm )

        LoadingModels ->
            case app.files of
                Downloading fraction ->
                    let
                        percent =
                            String.fromInt (floor (fraction * 100)) ++ "%"
                    in
                    ( "Loading recitation files · " ++ percent, "جارٍ تحميل ملفات التلاوة · " ++ percent, Calm )

                NotStarted ->
                    ( "Loading models…", "جارٍ تحميل نماذج التلاوة…", Calm )

                FilesReady ->
                    ( "Loading models…", "جارٍ تحميل نماذج التلاوة…", Calm )

        Listening _ Waiting _ ->
            let
                ayah =
                    String.fromInt (Practice.passage sel app.progress).first
            in
            ( "Listening · Start at ayah " ++ ayah, "أستمع إليك · ابدأ من الآية " ++ ayah, Good )

        Listening _ (Update Finding _) _ ->
            ( "Listening · Finding your place", "أستمع إليك · جارٍ تحديد موضعك", Calm )

        Listening _ (Update Ambiguous _) _ ->
            ( "Several possible matches", "أكثر من موضع محتمل", Calm )

        Listening _ (Update (Elsewhere at) _) _ ->
            case chapter app at.surah of
                Just c ->
                    ( "Matched " ++ c.name ++ " · Ayah " ++ String.fromInt at.ayah, "تطابق مع " ++ c.arabic ++ " · آية " ++ String.fromInt at.ayah, Warn )

                Nothing ->
                    ( "Outside this passage", "خارج المقطع المحدّد", Calm )

        Finishing _ ->
            ( "Checking recitation…", "جارٍ مراجعة التلاوة…", Calm )

        Failed ->
            ( "Please try again", "تعذّر الإكمال، حاول مجددًا", Bad )

        Denied ->
            ( "Allow microphone access", "اسمح باستخدام الميكروفون", Bad )

        Ready ->
            readyStatus app

        Listening _ (Update Following _) _ ->
            progressStatus app

        Review ->
            progressStatus app


readyStatus : App -> ( String, String, Tone )
readyStatus app =
    let
        sel =
            app.sheet.selection

        ayah =
            String.fromInt sel.first
    in
    case app.display of
        Read ->
            ( "Hold an ayah to start there", "اضغط مطوّلًا على آية للبدء منها", Calm )

        Recall ->
            if app.progress == Practice.emptyProgress then
                ( "Start at ayah " ++ ayah, "ابدأ من الآية " ++ ayah, Good )

            else
                case Practice.remaining sel app.progress of
                    ( _, at ) :: _ ->
                        ( "Next · Ayah " ++ String.fromInt at.ayah ++ ", word " ++ String.fromInt at.word
                        , "التالي · آية " ++ String.fromInt at.ayah ++ "، كلمة " ++ String.fromInt at.word
                        , Good
                        )

                    [] ->
                        ( "All words revealed", "ظهرت كل الكلمات", Calm )


progressStatus : App -> ( String, String, Tone )
progressStatus app =
    let
        sel =
            app.sheet.selection

        reviewing =
            app.take == Review
    in
    case visibleCorrection app of
        Just ( at, Flagged SkippedPassage ) ->
            if reviewing then
                ( "Skipped ayah " ++ String.fromInt at.ayah, "تركت الآية " ++ String.fromInt at.ayah, Bad )

            else
                ( "You skipped ayah " ++ String.fromInt at.ayah ++ " · Go back to it", "تركت الآية " ++ String.fromInt at.ayah ++ " · ارجع إليها", Bad )

        Just ( at, c ) ->
            let
                ( en, ar ) =
                    Tilawa.names c
            in
            ( en ++ " · Ayah " ++ String.fromInt at.ayah ++ ", word " ++ String.fromInt at.word
            , ar ++ " · آية " ++ String.fromInt at.ayah ++ "، كلمة " ++ String.fromInt at.word
            , Bad
            )

        Nothing ->
            if stuck app then
                ( "Stuck? Tap Word for a hint", "توقفت؟ اضغط «كلمة» للتلميح", Warn )

            else
                let
                    count =
                        String.fromInt (Practice.shownCount sel app.progress)

                    total =
                        String.fromInt (List.length sel.words)

                    ( en, ar ) =
                        if reviewing then
                            ( "Review", "مراجعة" )

                        else
                            ( "Following", "متابعة" )
                in
                ( en ++ " · " ++ count ++ "/" ++ total ++ " words", ar ++ " · " ++ count ++ " من " ++ total ++ " كلمة", Good )


detail : Language -> Correction -> Location -> String
detail language c at =
    case c of
        Measured madd ->
            let
                range =
                    if madd.min == madd.max then
                        String.fromInt madd.min

                    else
                        String.fromInt madd.min ++ "–" ++ String.fromInt madd.max

                held =
                    String.fromFloat (toFloat (round (madd.held * 10)) / 10)
            in
            pick language
                ("Heard ≈" ++ held ++ " · Aim for " ++ range ++ " counts")
                ("نحو " ++ held ++ " حركة · المطلوب " ++ range)

        Flagged MissingShadda ->
            pick language "Hold the doubled sound" "أعطِ الحرف المشدّد حقّه"

        Flagged _ ->
            pick language
                ("Ayah " ++ String.fromInt at.ayah ++ " · Word " ++ String.fromInt at.word)
                ("آية " ++ String.fromInt at.ayah ++ " · الكلمة " ++ String.fromInt at.word)



-- PICKER


{-| Normalize only the search key. The displayed words keep every Quranic sign.
-}
normalize : String -> String
normalize value =
    value
        |> String.toList
        |> List.filterMap
            (\c ->
                let
                    code =
                        Char.toCode c
                in
                if List.member c [ 'أ', 'إ', 'آ', 'ٱ' ] then
                    Just 'ا'

                else if c == 'ى' then
                    Just 'ي'

                else if code >= 0x0660 && code <= 0x0669 then
                    Just (Char.fromCode (code - 0x0660 + 0x30))

                else if code >= 0x06F0 && code <= 0x06F9 then
                    Just (Char.fromCode (code - 0x06F0 + 0x30))

                else if c == 'ـ' || (code >= 0x064B && code <= 0x065F) || code == 0x0670 || (code >= 0x06D6 && code <= 0x06ED) then
                    Nothing

                else if Char.isAlphaNum c || code >= 0x0621 && code <= 0x064A || code > 0x7F && code /= 0xA0 && not (List.member c [ ' ', '\'', '’', '-', '·' ]) then
                    Just (Char.toLower c)

                else
                    Nothing
            )
        |> String.fromList


pageNumber : String -> Maybe Int
pageNumber query =
    String.toInt query
        |> Maybe.andThen
            (\n ->
                if n >= 1 && n <= 604 && String.all Char.isDigit query then
                    Just n

                else
                    Nothing
            )


tabNumber : Tab -> Section -> Maybe Int
tabNumber tab section =
    case tab of
        Surahs ->
            if section.ayah == 1 || Book.startsJuz section then
                Just section.surah

            else
                Nothing

        Juz ->
            if Book.startsJuz section then
                Just section.juz

            else
                Nothing

        Rub ->
            section.rub



-- VIEW


view : Model -> Html Msg
view model =
    case model of
        Broken reason ->
            div [ A.class "broken" ] [ text "Couldn’t open Hifz · تعذّر فتح حفظ", Html.small [] [ text reason ] ]

        Running app ->
            div
                [ A.class "app"
                , A.lang (I18n.code app.language)
                , A.dir (I18n.dir app.language)
                ]
                [ Ornaments.defs app.ornaments
                , filesBar app
                , installCard app
                , case app.screen of
                    Reader ->
                        reader app

                    Picker ->
                        picker app

                    LoadingPage page _ _ ->
                        div [ A.class "loading-page" ]
                            [ text (pick app.language "Loading page " "جارٍ تحميل الصفحة " ++ String.fromInt page ++ "…") ]
                ]


{-| Waits while a take is running, so it never covers recitation.
-}
installCard : App -> Html Msg
installCard app =
    let
        card body actions =
            div
                [ A.class "install-card"
                , A.attribute "role" "dialog"
                , A.attribute "aria-labelledby" "install-title"
                ]
                [ Html.strong [ A.id "install-title" ] [ text (pick app.language "Add Hifz to your home screen" "أضف حفظ إلى الشاشة الرئيسية") ]
                , Html.p [] [ text body ]
                , div [ A.class "install-actions" ] actions
                ]

        later label =
            button [ E.onClick DismissInstall ] [ text label ]
    in
    if Practice.active app.take then
        text ""

    else
        case app.installOffer of
            NoOffer ->
                text ""

            BrowserPrompt ->
                card (pick app.language "Open it like an app, full screen." "افتحه كتطبيق بملء الشاشة.")
                    [ later (pick app.language "Not now" "ليس الآن")
                    , button [ A.class "primary", E.onClick Install ] [ text (pick app.language "Install" "تثبيت") ]
                    ]

            HomeScreenSteps ->
                card (pick app.language "Tap Share, then Add to Home Screen." "اضغط مشاركة، ثم إضافة إلى الشاشة الرئيسية.")
                    [ later (pick app.language "Got it" "حسنًا") ]


filesBar : App -> Html Msg
filesBar app =
    case app.files of
        Downloading fraction ->
            div
                [ A.class "files"
                , A.attribute "role" "progressbar"
                , A.attribute "aria-label" (pick app.language "Recitation files" "ملفات التلاوة")
                , A.attribute "aria-valuenow" (String.fromInt (floor (fraction * 100)))
                , A.attribute "aria-valuemin" "0"
                , A.attribute "aria-valuemax" "100"
                ]
                [ div [ A.class "files-fill", A.style "width" (String.fromFloat (fraction * 100) ++ "%") ] [] ]

        NotStarted ->
            text ""

        FilesReady ->
            text ""


reader : App -> Html Msg
reader app =
    let
        width =
            app.viewport.width

        height =
            app.viewport.height

        above =
            max 1 (height - 3 * 48)

        beside =
            width - 272 - 12

        ratio =
            pageRatio app

        side =
            width > height && width >= 460 && beside >= above * ratio
    in
    if side then
        div [ A.class "reader side" ]
            [ div [ A.class "paper-column", A.style "width" (String.fromFloat (min (height * ratio) beside) ++ "px") ] [ paper app ]
            , div [ A.class "side-controls" ] [ toolbar app ]
            ]

    else
        div [ A.class "reader", A.style "max-width" (String.fromFloat (max 720 (height * ratio + 380)) ++ "px") ] [ paper app, toolbar app ]


pageStyle : App -> PageStyle
pageStyle app =
    Ornaments.resolve app.pageStyle app.viewport


{-| The widest a page gets for its height, over both layouts, so turning
between pages 2 and 3 never changes the reader's layout.
-}
pageRatio : App -> Float
pageRatio app =
    [ True, False ]
        |> List.map (Ornaments.frame app.ornaments (pageStyle app) >> (\fr -> fr.width / fr.height))
        |> List.foldl max 0


paper : App -> Html Msg
paper app =
    let
        -- Another page shows the practice kept for it.
        progressOn sheet =
            if sheet.data.number == app.sheet.data.number then
                app.progress

            else
                Dict.get sheet.data.number app.sessions
                    |> Maybe.map .progress
                    |> Maybe.withDefault Practice.emptyProgress

        panel left sheet =
            ( String.fromInt sheet.data.number
            , div [ A.class "panel", A.style "left" (String.fromInt left ++ "%") ]
                [ Sheet.view app.ornaments (surround sheet) (progressOn sheet) app.display sheet ]
            )

        surround sheet =
            case pageStyle app of
                Ornaments.Full ->
                    Sheet.Printed (Sheet.running app.chapters app.sections sheet)

                Ornaments.Compact ->
                    Sheet.Bare

        side other =
            if other.data.number > app.sheet.data.number then
                -100

            else
                100

        ( offset, motion, panels ) =
            case app.swipe of
                Idle ->
                    ( 0, "none", [ panel 0 app.sheet ] )

                Fetching dx ->
                    ( dx, "none", [ panel 0 app.sheet ] )

                Dragging dx _ next ->
                    ( dx, "none", [ panel 0 app.sheet, panel (side next) next ] )

                Returning next ->
                    ( 0, "transform 0.28s ease-out", [ panel 0 app.sheet, panel (side next) next ] )

                Turning edge previous ->
                    ( edge
                    , "transform 0.38s cubic-bezier(0.28, 0.36, 0.34, 1)"
                    , [ panel 0 previous, panel (negate (side previous)) app.sheet ]
                    )
    in
    div
        [ A.class "paper"
        , E.on "pointerdown" downDecoder
        , E.on "pointermove" moveDecoder
        , E.on "pointerup" (D.succeed (Up False))
        , E.on "pointercancel" (D.succeed (Up True))
        , E.preventDefaultOn "contextmenu" (D.succeed ( Focused, True ))
        ]
        [ Keyed.node "div"
            [ A.class "strip"
            , A.style "transform" ("translateX(" ++ String.fromFloat offset ++ "px)")
            , A.style "transition" motion
            , E.on "transitionend" (D.succeed Settled)
            ]
            (List.sortBy Tuple.first panels)
        ]


toolbar : App -> Html Msg
toolbar app =
    let
        language =
            app.language

        sel =
            app.sheet.selection

        n =
            app.sheet.data.number

        busy =
            Practice.active app.take

        finishing =
            isFinishing app.take

        name =
            chapter app sel.surah |> Maybe.map (chapterName language) |> Maybe.withDefault (pick language "Hifz" "حفظ")

        done =
            List.isEmpty (Practice.remaining sel app.progress)

        nudge =
            stuck app

        hint key en ar h =
            button
                [ A.class "hint"
                , A.classList [ ( "nudge", nudge && h == HintWord ) ]
                , A.attribute "aria-label" (pick language ("Reveal " ++ key) ("كشف " ++ ar))
                , A.disabled done
                , E.onClick (Reveal h)
                ]
                [ text (pick language en ar) ]

        ( mic, micAr ) =
            if busy then
                ( "Stop", "إيقاف" )

            else
                ( "Recite", "تسميع" )
    in
    -- Keep the same thumb positions in both languages. Only text follows the
    -- locale here, so Recite always lands in the bottom-right corner.
    div [ A.class "toolbar", A.dir "ltr" ]
        [ controls app
        , div [ A.class "navigation" ]
            [ button
                [ A.class "turn"
                , A.attribute "aria-label" (pick language "Next page" "الصفحة التالية")
                , A.disabled (finishing || n == 604)
                , E.onClick (TurnTo (n + 1))
                ]
                [ text "‹" ]
            , button
                [ A.class "title"
                , A.attribute "aria-label" (pick language "Choose surah or page" "اختر سورة أو صفحة")
                , A.dir (I18n.dir language)
                , A.disabled busy
                , E.onClick ShowPicker
                ]
                [ span [ A.class "name" ] [ text (name ++ "  ▾") ]
                , span [ A.class "where" ]
                    [ text
                        (pick language "Page" "صفحة"
                            ++ " "
                            ++ String.fromInt n
                            ++ "   ·   "
                            ++ pick language "Ayah" "آية"
                            ++ " "
                            ++ String.fromInt sel.first
                            ++ "–"
                            ++ String.fromInt sel.last
                        )
                    ]
                ]
            , button
                [ A.class "turn"
                , A.attribute "aria-label" (pick language "Previous page" "الصفحة السابقة")
                , A.disabled (finishing || n == 1)
                , E.onClick (TurnTo (n - 1))
                ]
                [ text "›" ]
            ]
        , div [ A.class "actions" ]
            [ hint "ayah" "Ayah" "آية" HintAyah
            , hint "line" "Line" "سطر" HintLine
            , hint "word" "Word" "كلمة" HintWord
            , button
                [ A.class "recite"
                , A.classList [ ( "busy", busy ) ]
                , A.disabled finishing
                , E.onClick Recite
                ]
                [ text (pick language mic micAr) ]
            ]
        ]


controls : App -> Html Msg
controls app =
    let
        language =
            app.language
    in
    case Practice.details app.progress |> Maybe.andThen (\( at, c ) -> Sheet.wordText app.sheet at |> Maybe.map (\word -> ( at, c, word ))) of
        Just ( at, c, word ) ->
            let
                ( en, ar ) =
                    Tilawa.names c
            in
            div [ A.class "controls correction" ]
                [ div [ A.class "message", A.dir (I18n.dir language) ]
                    [ span [ A.class "headline" ] [ text (pick language en ar ++ " · " ++ word) ]
                    , span [ A.class "body" ] [ text (detail language c at) ]
                    ]
                , button
                    [ A.class "small close"
                    , A.attribute "aria-label" (pick language "Close correction" "إغلاق الملاحظة")
                    , E.onClick CloseCorrection
                    ]
                    [ text "×" ]
                ]

        Nothing ->
            let
                ( en, ar, tone ) =
                    status app

                message =
                    pick language en ar

                extra =
                    case app.take of
                        Listening _ tracking level ->
                            [ meter language level tracking ]

                        Review ->
                            if Practice.marked app.progress == [] then
                                []

                            else
                                [ span [ A.class "note" ] [ text (pick language "Tap a marked word" "اضغط على كلمة معلّمة") ] ]

                        Ready ->
                            []

                        Preparing ->
                            []

                        LoadingModels ->
                            []

                        Finishing _ ->
                            []

                        Denied ->
                            []

                        Failed ->
                            []

                body =
                    span [ A.class ("feedback " ++ toneClass tone) ] [ text message ] :: extra

                statusView =
                    case visibleCorrection app of
                        Just ( at, _ ) ->
                            button [ A.class "message status", A.dir (I18n.dir language), E.onClick (Inspect at) ] body

                        Nothing ->
                            div [ A.class "message status", A.dir (I18n.dir language) ] body

                retryButton =
                    case retry app of
                        Just at ->
                            [ button
                                [ A.class "small"
                                , A.attribute "aria-label" (pick language ("Retry from ayah " ++ String.fromInt at.ayah) ("أعد من الآية " ++ String.fromInt at.ayah))
                                , E.onClick (Retry at)
                                ]
                                [ text (pick language "Retry" "أعد") ]
                            ]

                        Nothing ->
                            []

                toggle =
                    case app.display of
                        Read ->
                            pick language "Hide" "إخفاء"

                        Recall ->
                            pick language "Show" "إظهار"
            in
            div [ A.class "controls" ]
                (statusView :: retryButton ++ [ button [ A.class "small", E.onClick Toggle ] [ text toggle ] ])


toneClass : Tone -> String
toneClass tone =
    case tone of
        Calm ->
            "calm"

        Good ->
            "good"

        Warn ->
            "warn"

        Bad ->
            "bad"


meter : Language -> Meter -> Tracking -> Html Msg
meter language level tracking =
    let
        bars =
            case level of
                Signal n ->
                    n

                Starting ->
                    0

                QuietSince _ ->
                    0

                Low _ ->
                    0

                Silent ->
                    0

        quiet =
            case level of
                Low _ ->
                    True

                Silent ->
                    True

                Starting ->
                    False

                QuietSince _ ->
                    False

                Signal _ ->
                    False

        -- Once Tilawa follows the reciter, silence is a pause, not a quiet microphone.
        isFollowing =
            case tracking of
                Update Following _ ->
                    True

                Update _ _ ->
                    False

                Waiting ->
                    False

        scale =
            span
                [ A.class "meter"
                , A.attribute "role" "img"
                , A.attribute "aria-label" (pick language ("Mic level " ++ String.fromInt bars ++ " of 5") ("مستوى الصوت " ++ String.fromInt bars ++ " من 5"))
                ]
                (List.indexedMap
                    (\i h ->
                        span [ A.classList [ ( "bar", True ), ( "on", i < bars ) ], A.style "height" (String.fromInt h ++ "px") ] []
                    )
                    [ 6, 8, 10, 12, 14 ]
                )

        low =
            if quiet && not isFollowing then
                [ span [ A.class "low" ] [ text (pick language "Low mic level" "الصوت منخفض") ] ]

            else
                []

        delay =
            case tracking of
                Waiting ->
                    []

                Update _ ms ->
                    let
                        seconds =
                            String.fromFloat (toFloat (round (ms / 100)) / 10)

                        fixed =
                            if String.contains "." seconds then
                                seconds

                            else
                                seconds ++ ".0"
                    in
                    [ span [ A.classList [ ( "delay", True ), ( "late", ms >= 1000 ) ] ]
                        [ text (pick language (fixed ++ "s delay") ("تأخير " ++ fixed ++ " ث")) ]
                    ]
    in
    span [ A.class "levels" ] (scale :: low ++ delay)


picker : App -> Html Msg
picker app =
    let
        language =
            app.language

        query =
            normalize app.query

        sel =
            app.sheet.selection

        name =
            chapter app sel.surah |> Maybe.map (chapterName language) |> Maybe.withDefault (pick language "Mushaf" "المصحف")

        ( settingsEn, settingsAr ) =
            if app.updateReady then
                ( "Update", "تحديث" )

            else
                ( "Settings", "الإعدادات" )

        -- Settings stays left and Continue right in both languages, within thumb reach.
        header =
            div [ A.class "header", A.dir "ltr" ]
                [ span [ A.class "brand", A.dir (I18n.dir language) ] [ text (pick language "Hifz" "حفظ") ]
                , button [ A.class "settings", A.classList [ ( "update", app.updateReady ) ], A.dir (I18n.dir language), E.onClick Settings ] [ text (pick language settingsEn settingsAr) ]
                , button
                    [ A.class "resume"
                    , A.dir (I18n.dir language)
                    , A.attribute "aria-label"
                        (pick language
                            ("Continue " ++ name ++ ", page " ++ String.fromInt app.sheet.data.number ++ ", ayah " ++ String.fromInt sel.first)
                            ("تابع من سورة " ++ name ++ " صفحة " ++ String.fromInt app.sheet.data.number ++ "، آية " ++ String.fromInt sel.first)
                        )
                    , E.onClick Resume
                    ]
                    [ span [ A.class "where" ] [ text (pick language "Continue on page" "تابع من صفحة" ++ " " ++ String.fromInt app.sheet.data.number) ]
                    , span [ A.class "name" ] [ text (name ++ "  " ++ String.fromInt sel.surah ++ ":" ++ String.fromInt sel.first) ]
                    ]
                ]

        tabs =
            div [ A.class "tabs", A.attribute "role" "tablist" ]
                (List.map
                    (\( tab, en, ar ) ->
                        button
                            [ A.classList [ ( "tab", True ), ( "active", tab == app.tab ) ]
                            , A.attribute "role" "tab"
                            , A.attribute "aria-selected"
                                (if tab == app.tab then
                                    "true"

                                 else
                                    "false"
                                )
                            , E.onClick (SetTab tab)
                            ]
                            [ text (pick language en ar) ]
                    )
                    [ ( Surahs, "Surahs", "السور" ), ( Juz, "Juz", "الأجزاء" ), ( Rub, "Rubʿ", "الأرباع" ) ]
                )

        search =
            Html.form [ A.class "search", E.onSubmit SubmitQuery ]
                (input
                    [ A.id "query"
                    , A.type_ "search"
                    , A.value app.query
                    , A.placeholder (pick language "Name, opening words or page" "اسم السورة أو مطلع الآية أو الصفحة")
                    , A.attribute "aria-label" (pick language "Search by name, opening words, number or page" "بحث بالاسم أو أول الكلمات أو الرقم أو الصفحة")
                    , A.attribute "enterkeyhint" "go"
                    , A.autocomplete False
                    , E.onInput Query
                    ]
                    []
                    :: (if app.query == "" then
                            []

                        else
                            [ button [ A.type_ "button", A.class "clear", A.attribute "aria-label" (pick language "Clear search" "مسح البحث"), E.onClick ClearQuery ] [ text "×" ] ]
                       )
                )
    in
    -- Controls sit under the list, within thumb reach.
    div [ A.class "picker" ]
        [ Keyed.node "div" [ A.class "results" ] [ ( tabKey app.tab ++ "-" ++ query, results app query ) ]
        , tabs
        , header
        , search
        ]


tabKey : Tab -> String
tabKey tab =
    case tab of
        Surahs ->
            "surahs"

        Juz ->
            "juz"

        Rub ->
            "rub"


results : App -> String -> Html Msg
results app query =
    let
        language =
            app.language

        items =
            app.sections
                |> List.filterMap
                    (\section ->
                        Maybe.map2 (\number c -> ( section, c, number ))
                            (tabNumber app.tab section)
                            (chapter app section.surah)
                    )
                |> List.filter
                    (\( section, c, number ) ->
                        query
                            == ""
                            || String.fromInt number
                            == query
                            || List.any (\v -> String.contains query (normalize v)) [ c.name, c.arabic, section.opening ]
                    )

        lead =
            case pageNumber query of
                Just n ->
                    [ button [ A.class "jump", E.onClick (Open n Nothing) ] [ text (pick language "Open page " "افتح الصفحة " ++ String.fromInt n) ] ]

                Nothing ->
                    if List.isEmpty items then
                        [ div [ A.class "empty" ] [ text (pick language "No matches" "لا توجد نتائج") ] ]

                    else
                        []

        grouped =
            groupByJuz items
                |> List.concatMap
                    (\group ->
                        let
                            heading =
                                case ( app.tab, group ) of
                                    ( Juz, _ ) ->
                                        []

                                    ( _, ( section, _, _ ) :: _ ) ->
                                        [ div [ A.class "juz" ] [ span [] [ text (pick language "JUZ " "الجزء " ++ String.fromInt section.juz) ], Html.hr [] [] ] ]

                                    ( _, [] ) ->
                                        []
                        in
                        heading ++ List.map (entry language) group
                    )
    in
    div [ A.class "list" ] (lead ++ grouped)


groupByJuz : List ( Section, Chapter, Int ) -> List (List ( Section, Chapter, Int ))
groupByJuz items =
    List.foldr
        (\(( section, _, _ ) as item) groups ->
            case groups of
                ((( first, _, _ ) :: _) as group) :: rest ->
                    if first.juz == section.juz then
                        (item :: group) :: rest

                    else
                        [ item ] :: groups

                _ ->
                    [ item ] :: groups
        )
        []
        items


entry : Language -> ( Section, Chapter, Int ) -> Html Msg
entry language ( section, c, number ) =
    let
        name =
            chapterName language c

        subtitle =
            pick language "Ayah" "آية" ++ " " ++ String.fromInt section.ayah ++ " · " ++ pick language "p." "ص" ++ " " ++ String.fromInt section.page
    in
    button
        [ A.class "entry"
        , A.attribute "aria-label" (String.fromInt number ++ "  " ++ name ++ "  " ++ subtitle ++ "  " ++ section.opening)
        , E.onClick (Open section.page (Just { surah = section.surah, ayah = section.ayah }))
        ]
        [ span [ A.class "number" ] [ text (String.fromInt number) ]
        , span [ A.class "text" ]
            [ span [ A.class "top" ] [ span [ A.class "name" ] [ text name ], span [ A.class "subtitle" ] [ text subtitle ] ]
            , span [ A.class "opening", A.lang "ar", A.dir "rtl" ] [ text section.opening ]
            ]
        ]



-- MAIN


subscriptions : Model -> Sub Msg
subscriptions model =
    case model of
        Broken _ ->
            Sub.none

        Running _ ->
            Sub.batch
                [ pageLoaded PageLoaded
                , pageFailed PageFailed
                , recitation Recitation
                , languageChanged LanguageChanged
                , pageStyleChanged PageStyleChanged
                , updateReady UpdateReady
                , files FilesChanged
                , find (\_ -> Find)
                , installOffer InstallOffered
                , Browser.Events.onResize (\w h -> Resized (toFloat w) (toFloat h))
                , Browser.Events.onKeyDown keyDecoder
                ]


main : Program D.Value Model Msg
main =
    Browser.element
        { init = init
        , update = update
        , view = view
        , subscriptions = subscriptions
        }
