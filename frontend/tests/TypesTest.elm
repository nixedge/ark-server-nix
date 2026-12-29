module TypesTest exposing (tests)

import Expect
import Json.Decode as D
import Test exposing (..)
import Types exposing (..)


tests : Test
tests =
    describe "Operator state"
        [ test "unknown players remain unknown" <|
            \_ ->
                D.decodeString mapDecoder "{\"id\":\"island\",\"title\":\"Island\",\"serviceState\":\"active\",\"readiness\":\"ready\",\"players\":{\"count\":null},\"statusText\":\"Live\",\"guarded\":false,\"guardReason\":null}"
                    |> Result.map .players
                    |> Expect.equal (Ok Nothing)
        , test "snapshot selection follows identity" <|
            \_ ->
                preserveSelection (Just "chosen") [ Snapshot "new" "today" "daily", Snapshot "chosen" "yesterday" "daily" ]
                    |> Expect.equal (Just "chosen")
        , test "pruned snapshot selection cannot be restored" <|
            \_ ->
                preserveSelection (Just "gone") [ Snapshot "other" "today" "daily" ]
                    |> Expect.equal Nothing
        , test "disruptive operations need confirmation" <|
            \_ ->
                List.map disruptive [ Start, Stop, Restart, Save, CheckUpdates, Upgrade, Restore ]
                    |> Expect.equal [ False, True, True, False, False, True, True ]
        ]
