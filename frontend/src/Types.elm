module Types exposing (..)

import Json.Decode as D exposing (Decoder)
import Json.Encode as E


type Kind
    = Start
    | Stop
    | Restart
    | Save
    | CheckUpdates
    | Upgrade
    | Restore


kindName : Kind -> String
kindName kind =
    case kind of
        Start ->
            "start"

        Stop ->
            "stop"

        Restart ->
            "restart"

        Save ->
            "save"

        CheckUpdates ->
            "check_updates"

        Upgrade ->
            "upgrade"

        Restore ->
            "restore"


type alias Action =
    { kind : Kind, target : String, snapshot : Maybe String }


encodeAction : Action -> E.Value
encodeAction action =
    E.object
        ([ ( "kind", E.string (kindName action.kind) ), ( "target", E.string action.target ) ]
            ++ (case action.snapshot of
                    Just name ->
                        [ ( "snapshotName", E.string name ) ]

                    Nothing ->
                        []
               )
        )


disruptive : Kind -> Bool
disruptive kind =
    List.member kind [ Stop, Restart, Upgrade, Restore ]


type alias MapStatus =
    { id : String, title : String, state : String, readiness : String, players : Maybe Int, status : String, guarded : Bool, guardReason : Maybe String }


mapDecoder : Decoder MapStatus
mapDecoder =
    D.map8 MapStatus
        (D.field "id" D.string)
        (D.field "title" D.string)
        (D.field "serviceState" D.string)
        (D.field "readiness" D.string)
        (D.at [ "players", "count" ] (D.nullable D.int))
        (D.field "statusText" D.string)
        (D.field "guarded" D.bool)
        (D.field "guardReason" (D.nullable D.string))


type alias Operation =
    { id : String, target : String, kind : String, state : String, stage : String, error : Maybe String, acceptedAt : String }


operationDecoder : Decoder Operation
operationDecoder =
    D.map7 Operation
        (D.field "id" D.string)
        (D.at [ "action", "target" ] D.string)
        (D.at [ "action", "kind" ] D.string)
        (D.field "state" D.string)
        (D.field "stage" D.string)
        (D.field "error" (D.nullable D.string))
        (D.field "acceptedAt" D.string)


type alias UpdateStatus =
    { installed : Maybe String, available : Maybe String, checkedAt : Maybe String, error : String }


updateDecoder : Decoder UpdateStatus
updateDecoder =
    D.map4 UpdateStatus
        (D.field "installedBuild" (D.nullable D.string))
        (D.field "availableBuild" (D.nullable D.string))
        (D.field "checkedAt" (D.nullable D.string))
        (D.field "error" D.string)


type alias Dashboard =
    { maps : List MapStatus, update : UpdateStatus, operations : List Operation, observedAt : String, observedEpoch : Int }


dashboardDecoder : Decoder Dashboard
dashboardDecoder =
    D.map5 Dashboard
        (D.field "maps" (D.list mapDecoder))
        (D.field "update" updateDecoder)
        (D.map2 (++) (D.field "activeOperations" (D.list operationDecoder)) (D.field "recentOperations" (D.list operationDecoder)))
        (D.field "observedAt" D.string)
        (D.field "observedEpoch" D.int)


type alias Snapshot =
    { name : String, createdAt : String, classification : String }


type alias SnapshotPage =
    { entries : List Snapshot, nextCursor : Maybe String, policy : String }


snapshotDecoder : Decoder SnapshotPage
snapshotDecoder =
    D.map3 SnapshotPage
        (D.field "entries" (D.list (D.map3 Snapshot (D.field "name" D.string) (D.field "createdAt" D.string) (D.field "classification" D.string))))
        (D.field "nextCursor" (D.nullable D.string))
        (D.field "policy" D.string)


type alias Preview =
    { id : String, maps : List MapStatus, expiresAt : String, unknown : Bool }


previewDecoder : Decoder Preview
previewDecoder =
    D.map4 Preview
        (D.field "id" D.string)
        (D.field "playerObservations" (D.list mapDecoder))
        (D.field "expiresAt" D.string)
        (D.field "unknownPlayers" D.bool)


isStale : Int -> Dashboard -> Bool
isStale now data =
    now // 1000 - data.observedEpoch > 15


preserveSelection : Maybe String -> List Snapshot -> Maybe String
preserveSelection selected entries =
    selected
        |> Maybe.andThen
            (\name ->
                if List.any (\entry -> entry.name == name) entries then
                    Just name

                else
                    Nothing
            )
