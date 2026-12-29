port module Main exposing (Model, Msg(..), init, main, update)

import Api
import Browser
import Html exposing (..)
import Html.Attributes exposing (..)
import Html.Events exposing (..)
import Http
import Json.Decode as D
import Json.Encode as E
import Task
import Time
import Types exposing (..)
import Url


port newIntent : E.Value -> Cmd msg


port intentReady : (String -> msg) -> Sub msg


port rememberIntent : String -> Cmd msg


port focusDialog : Bool -> Cmd msg


type alias Model =
    { data : Maybe Dashboard
    , selected : String
    , logs : List String
    , snapshots : SnapshotPage
    , snapshot : Maybe String
    , notice : String
    , polling : Bool
    , connected : Bool
    , clock : Int
    , pending : Maybe Action
    , preview : Maybe Preview
    , acknowledged : Bool
    , sending : Bool
    , uncertain : Maybe String
    }


type Msg
    = Tick Time.Posix
    | Status (Result Http.Error Dashboard)
    | Select String
    | Logs String (Result Http.Error (List String))
    | LoadSnapshots Bool
    | Snapshots String Bool (Result Http.Error SnapshotPage)
    | ChooseSnapshot String
    | RequestAction Action
    | PreviewReady Action (Result Http.Error Preview)
    | Acknowledge Bool
    | Cancel
    | Confirm
    | Intent String
    | Submitted (Result Http.Error Operation)
    | Recovered String (Result Http.Error Operation)
    | Recover
    | NoOp


init : D.Value -> ( Model, Cmd Msg )
init flags =
    let
        saved =
            D.decodeValue (D.field "pendingRequestId" (D.nullable D.string)) flags |> Result.withDefault Nothing

        model =
            { data = Nothing
            , selected = ""
            , logs = []
            , snapshots = { entries = [], nextCursor = Nothing, policy = "" }
            , snapshot = Nothing
            , notice = "Connecting to ARK…"
            , polling = True
            , connected = False
            , clock = 0
            , pending = Nothing
            , preview = Nothing
            , acknowledged = False
            , sending = False
            , uncertain = saved
            }
    in
    ( model, Cmd.batch [ Api.get "status" dashboardDecoder Status, Task.perform Tick Time.now, Maybe.map (\request -> Api.get ("requests/" ++ request) operationDecoder (Recovered request)) saved |> Maybe.withDefault Cmd.none ] )


stale : Model -> Bool
stale model =
    not model.connected || (model.data |> Maybe.map (isStale model.clock) |> Maybe.withDefault True)


fetchDetails : String -> Cmd Msg
fetchDetails name =
    Cmd.batch
        [ Api.get ("maps/" ++ name ++ "/logs") (D.field "lines" (D.list D.string)) (Logs name)
        , Api.get ("maps/" ++ name ++ "/snapshots") snapshotDecoder (Snapshots name False)
        ]


close : Model -> Model
close model =
    { model | pending = Nothing, preview = Nothing, acknowledged = False, sending = False }


update : Msg -> Model -> ( Model, Cmd Msg )
update msg model =
    case msg of
        Tick now ->
            let
                clock =
                    Time.posixToMillis now

                poll =
                    not model.polling && modBy 5 (clock // 1000) == 0
            in
            ( { model | clock = clock, polling = model.polling || poll }
            , if poll then
                Cmd.batch
                    [ Api.get "status" dashboardDecoder Status
                    , if model.selected == "" then
                        Cmd.none

                      else
                        Api.get ("maps/" ++ model.selected ++ "/logs") (D.field "lines" (D.list D.string)) (Logs model.selected)
                    ]

              else
                Cmd.none
            )

        Status (Ok data) ->
            let
                selected =
                    if List.any (\m -> m.id == model.selected) data.maps then
                        model.selected

                    else
                        List.head data.maps |> Maybe.map .id |> Maybe.withDefault ""
            in
            ( { model
                | data = Just data
                , selected = selected
                , polling = False
                , connected = True
                , notice =
                    if model.notice == "Connecting to ARK…" then
                        ""

                    else
                        model.notice
              }
            , if model.selected /= selected then
                fetchDetails selected

              else
                Cmd.none
            )

        Status (Err error) ->
            ( { model | polling = False, connected = False, notice = Api.failure error }, Cmd.none )

        Select name ->
            ( { model | selected = name, logs = [], snapshot = Nothing, snapshots = { entries = [], nextCursor = Nothing, policy = "" } }, fetchDetails name )

        Logs name result ->
            if model.selected /= name then
                ( model, Cmd.none )

            else
                ( { model | logs = Result.withDefault [ "Journal unavailable" ] result }, Cmd.none )

        LoadSnapshots more ->
            let
                cursor =
                    if more then
                        model.snapshots.nextCursor |> Maybe.map (\c -> "?cursor=" ++ Url.percentEncode c) |> Maybe.withDefault ""

                    else
                        ""
            in
            ( model, Api.get ("maps/" ++ model.selected ++ "/snapshots" ++ cursor) snapshotDecoder (Snapshots model.selected more) )

        Snapshots name more result ->
            if name /= model.selected then
                ( model, Cmd.none )

            else
                case result of
                    Err error ->
                        ( { model | notice = "Snapshots: " ++ Api.failure error, snapshot = Nothing }, Cmd.none )

                    Ok page ->
                        let
                            entries =
                                if more then
                                    model.snapshots.entries ++ page.entries

                                else
                                    page.entries
                        in
                        ( { model | snapshots = { page | entries = entries }, snapshot = preserveSelection model.snapshot entries }, Cmd.none )

        ChooseSnapshot name ->
            ( { model | snapshot = Just name }, Cmd.none )

        RequestAction action ->
            if stale model || model.sending || model.uncertain /= Nothing then
                ( model, Cmd.none )

            else if disruptive action.kind then
                ( { model | pending = Just action, preview = Nothing, acknowledged = False, sending = True, notice = "" }, Cmd.batch [ focusDialog True, Api.post "previews" (E.object [ ( "action", encodeAction action ) ]) previewDecoder (PreviewReady action) ] )

            else
                ( { model | pending = Just action, sending = True, notice = "" }, newIntent E.null )

        PreviewReady action result ->
            if model.pending /= Just action then
                ( model, Cmd.none )

            else
                case result of
                    Ok preview ->
                        ( { model | preview = Just preview, sending = False }, focusDialog True )

                    Err error ->
                        ( { model | sending = False, notice = Api.failure error, preview = Nothing }, Cmd.none )

        Acknowledge yes ->
            ( { model | acknowledged = yes }, Cmd.none )

        Cancel ->
            if model.sending && model.preview /= Nothing then
                ( model, Cmd.none )

            else
                ( close model, focusDialog False )

        Confirm ->
            if stale model || model.sending || model.preview == Nothing || (Maybe.map .unknown model.preview == Just True && not model.acknowledged) then
                ( model, Cmd.none )

            else
                ( { model | sending = True }, newIntent E.null )

        Intent requestId ->
            case model.pending of
                Nothing ->
                    ( model, Cmd.none )

                Just action ->
                    ( { model | uncertain = Just requestId }
                    , Api.post "operations"
                        (E.object [ ( "requestId", E.string requestId ), ( "action", encodeAction action ), ( "previewId", model.preview |> Maybe.map (.id >> E.string) |> Maybe.withDefault E.null ), ( "confirmUnknownPlayers", E.bool model.acknowledged ) ])
                        operationDecoder
                        Submitted
                    )

        Submitted result ->
            case result of
                Ok operation ->
                    ( { model | pending = Nothing, preview = Nothing, sending = False, uncertain = Nothing, notice = "Accepted: " ++ operation.kind ++ ". Follow progress in Operations." }, Cmd.batch [ rememberIntent "", focusDialog False, Api.get "status" dashboardDecoder Status ] )

                Err error ->
                    case error of
                        Http.BadStatus code ->
                            if code >= 500 then
                                ( { model | pending = Nothing, preview = Nothing, sending = False, notice = Api.failure error ++ " Submission outcome is uncertain; check it before another action." }, focusDialog False )

                            else
                                ( { model | pending = Nothing, preview = Nothing, sending = False, uncertain = Nothing, notice = Api.failure error }, Cmd.batch [ rememberIntent "", focusDialog False ] )

                        _ ->
                            ( { model | pending = Nothing, preview = Nothing, sending = False, notice = Api.failure error ++ " This request will not be retried." }, focusDialog False )

        Recover ->
            ( model, model.uncertain |> Maybe.map (\requestId -> Api.get ("requests/" ++ requestId) operationDecoder (Recovered requestId)) |> Maybe.withDefault Cmd.none )

        Recovered requestId result ->
            case result of
                Ok operation ->
                    ( { model | uncertain = Nothing, notice = "Recovered operation: " ++ operation.kind ++ " — " ++ operation.state }, rememberIntent "" )

                Err error ->
                    case error of
                        Http.BadStatus 404 ->
                            ( { model | uncertain = Nothing, notice = "No retained accepted operation for the previous request. Review operation history before issuing a new action." }, rememberIntent "" )

                        _ ->
                            ( { model | uncertain = Just requestId, notice = Api.failure error }, Cmd.none )

        NoOp ->
            ( model, Cmd.none )


buttonFor : Model -> String -> Kind -> String -> Html Msg
buttonFor model target kind label =
    button
        [ onClick (RequestAction { kind = kind, target = target, snapshot = Nothing })
        , disabled (stale model || model.sending || model.uncertain /= Nothing)
        , class
            (if List.member kind [ Stop, Upgrade ] then
                "button danger"

             else
                "button"
            )
        ]
        [ text label ]


mapCard : Model -> MapStatus -> Html Msg
mapCard model map =
    button
        [ class
            ("map-card "
                ++ (if model.selected == map.id then
                        "selected"

                    else
                        ""
                   )
            )
        , onClick (Select map.id)
        , attribute "aria-pressed"
            (if model.selected == map.id then
                "true"

             else
                "false"
            )
        ]
        [ div [ class "card-top" ]
            [ span [ class ("dot " ++ map.readiness) ] []
            , span [ class "eyebrow" ]
                [ text
                    (if map.guarded then
                        "MAINTENANCE"

                     else
                        String.toUpper map.state
                    )
                ]
            ]
        , h2 [] [ text map.title ]
        , div [ class "players" ] [ text (Maybe.map String.fromInt map.players |> Maybe.withDefault "?"), span [] [ text " players" ] ]
        , p [ class "muted" ]
            [ text
                (if map.guarded then
                    Maybe.withDefault "Maintenance guard active" map.guardReason

                 else if map.readiness == "ready" then
                    "Advertising for join"

                 else
                    map.status
                )
            ]
        ]


view : Model -> Browser.Document Msg
view model =
    let
        maps =
            model.data |> Maybe.map .maps |> Maybe.withDefault []

        selected =
            List.filter (\m -> m.id == model.selected) maps |> List.head

        operations =
            model.data |> Maybe.map .operations |> Maybe.withDefault []
    in
    { title = "ARK · Server control"
    , body =
        [ div [ class "app" ]
            [ header []
                [ div [] [ p [ class "eyebrow" ] [ text "LOCAL CONTROL / SURVIVAL ASCENDED" ], h1 [] [ text "ARK", span [] [ text " Command" ] ] ]
                , span
                    [ class
                        ("connection "
                            ++ (if stale model then
                                    "offline"

                                else
                                    ""
                               )
                        )
                    , attribute "role" "status"
                    ]
                    [ text
                        (if stale model then
                            "Observations stale"

                         else
                            "Connected · LAN"
                        )
                    ]
                ]
            , if model.notice == "" then
                text ""

              else
                div [ class "notice", attribute "role" "status" ] [ text model.notice ]
            , case model.uncertain of
                Just _ ->
                    div [ class "notice" ] [ text "A previous submission has an uncertain outcome. ", button [ onClick Recover ] [ text "Check outcome" ] ]

                Nothing ->
                    text ""
            , div [ class "section-title" ] [ h2 [] [ text "Worlds" ], span [ class "muted" ] [ text "Live observations · refreshed every 5 seconds" ] ]
            , div [ class "maps" ] (List.map (mapCard model) maps)
            , div [ class "toolbar" ] [ span [ class "eyebrow" ] [ text "ALL WORLDS" ], buttonFor model "all" Start "Start all", buttonFor model "all" Stop "Stop all", buttonFor model "all" Restart "Restart all", buttonFor model "all" Save "Save all" ]
            , div [ class "columns" ]
                [ section [ class "panel" ]
                    [ div [ class "section-title" ] [ h2 [] [ text (selected |> Maybe.map .title |> Maybe.withDefault "Select a world") ], span [ class "tag" ] [ text "WORLD CONTROLS" ] ]
                    , div [ class "toolbar" ] [ buttonFor model model.selected Start "Start", buttonFor model model.selected Stop "Stop", buttonFor model model.selected Restart "Restart", buttonFor model model.selected Save "Save world" ]
                    , h3 [] [ text "Recovery snapshots" ]
                    , p [ class "muted" ] [ text model.snapshots.policy ]
                    , div [ class "snapshot-list" ]
                        (List.map
                            (\s ->
                                label
                                    [ class
                                        ("snapshot "
                                            ++ (if model.snapshot == Just s.name then
                                                    "chosen"

                                                else
                                                    ""
                                               )
                                        )
                                    ]
                                    [ input [ type_ "radio", name "snapshot", checked (model.snapshot == Just s.name), onClick (ChooseSnapshot s.name) ] [], div [] [ strong [] [ text s.createdAt ], small [] [ text s.name ] ], span [ class "tag" ] [ text s.classification ] ]
                            )
                            model.snapshots.entries
                        )
                    , div [ class "toolbar" ]
                        [ button [ class "button", onClick (LoadSnapshots False) ] [ text "Refresh snapshots" ]
                        , if model.snapshots.nextCursor == Nothing then
                            text ""

                          else
                            button [ class "button", onClick (LoadSnapshots True) ] [ text "Load more" ]
                        , button [ class "button danger", disabled (stale model || model.snapshot == Nothing || model.uncertain /= Nothing || model.sending), onClick (RequestAction { kind = Restore, target = model.selected, snapshot = model.snapshot }) ] [ text "Restore selected…" ]
                        ]
                    ]
                , section [ class "panel" ]
                    [ h2 [] [ text "Installation" ]
                    , case model.data of
                        Nothing ->
                            p [ class "muted" ] [ text "Waiting for build information…" ]

                        Just data ->
                            div [] [ p [] [ text ("Installed build " ++ Maybe.withDefault "unknown" data.update.installed) ], p [] [ text ("Available build " ++ Maybe.withDefault "unknown" data.update.available) ], p [ class "muted" ] [ text ("Last checked: " ++ Maybe.withDefault "never" data.update.checkedAt) ], p [ class "error" ] [ text data.update.error ] ]
                    , div [ class "toolbar" ] [ buttonFor model "installation" CheckUpdates "Check for updates", buttonFor model "installation" Upgrade "Upgrade all…" ]
                    , h3 [] [ text "Operations" ]
                    , div [ class "operations", attribute "aria-live" "polite" ] (List.map (\op -> article [ class "operation" ] [ div [ class "section-title" ] [ strong [] [ text (op.kind ++ " · " ++ op.target) ], span [ class ("tag " ++ op.state) ] [ text op.state ] ], p [] [ text op.stage ], p [ class "error" ] [ text (Maybe.withDefault "" op.error) ], small [] [ text op.acceptedAt ] ]) operations)
                    ]
                ]
            , section [ class "panel" ] [ div [ class "section-title" ] [ h2 [] [ text "Recent journal" ], span [ class "tag" ] [ text model.selected ] ], pre [] [ text (String.join "\n" model.logs) ] ]
            , footer [] [ text "Trusted LAN control · Saves and recovery are managed on the server" ]
            ]
        , confirmation model
        ]
    }


confirmation : Model -> Html Msg
confirmation model =
    case model.pending of
        Just action ->
            if not (disruptive action.kind) then
                text ""

            else
                div [ class "modal-backdrop" ]
                    [ div
                        [ class "modal"
                        , id "confirmation"
                        , tabindex -1
                        , attribute "role" "dialog"
                        , attribute "aria-modal" "true"
                        , attribute "aria-labelledby" "confirm-title"
                        , on "keydown"
                            (D.field "key" D.string
                                |> D.andThen
                                    (\key ->
                                        if key == "Escape" then
                                            D.succeed Cancel

                                        else
                                            D.fail "other key"
                                    )
                            )
                        ]
                        [ p [ class "eyebrow" ] [ text "CONFIRM OPERATION" ]
                        , h2 [ id "confirm-title" ] [ text (kindName action.kind ++ " · " ++ action.target) ]
                        , case model.preview of
                            Nothing ->
                                p []
                                    [ text
                                        (if model.sending then
                                            "Checking current players and affected worlds…"

                                         else
                                            "Confirmation unavailable. Cancel and request again."
                                        )
                                    ]

                            Just preview ->
                                div []
                                    [ p [] [ text "Affected worlds and current players:" ]
                                    , ul [] (List.map (\m -> li [] [ text (m.title ++ ": " ++ (Maybe.map String.fromInt m.players |> Maybe.withDefault "unknown") ++ " players") ]) preview.maps)
                                    , if action.kind == Restore then
                                        div [ class "notice" ] [ strong [] [ text (Maybe.withDefault "" action.snapshot) ], p [] [ text "Restores this world's world and player profiles. Shared settings and cluster data are outside this restore. Newer snapshots are retained; a safety snapshot is created." ] ]

                                      else
                                        p [] [ text "This operation can disconnect players. Worlds save before stopping." ]
                                    , if preview.unknown then
                                        label [ class "acknowledge" ] [ input [ type_ "checkbox", checked model.acknowledged, onCheck Acknowledge ] [], text " I understand that some player counts are unknown." ]

                                      else
                                        text ""
                                    , p [ class "muted" ] [ text ("Confirmation expires " ++ preview.expiresAt) ]
                                    ]
                        , div [ class "toolbar" ]
                            [ button [ id "cancel-action", class "button", onClick Cancel, disabled (model.sending && model.preview /= Nothing) ] [ text "Cancel" ]
                            , button [ class "button danger", onClick Confirm, disabled (stale model || model.sending || model.preview == Nothing || (Maybe.map .unknown model.preview == Just True && not model.acknowledged)) ]
                                [ text
                                    (if model.sending && model.preview /= Nothing then
                                        "Submitting…"

                                     else
                                        "Confirm operation"
                                    )
                                ]
                            ]
                        ]
                    ]

        Nothing ->
            text ""


main : Program D.Value Model Msg
main =
    Browser.document { init = init, update = update, view = view, subscriptions = \_ -> Sub.batch [ Time.every 1000 Tick, intentReady Intent ] }
