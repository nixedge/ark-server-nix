module InteractionTest exposing (tests)

import Expect
import Http
import Json.Encode as E
import Main exposing (Msg(..))
import Test exposing (..)
import Types exposing (..)


tests : Test
tests =
    let
        initial =
            Main.init E.null |> Tuple.first

        operation =
            Operation "job" "island" "restart" "running" "Starting" Nothing "now"

        dashboard =
            Dashboard [] (UpdateStatus Nothing Nothing Nothing "") [ operation ] "now" 100
    in
    describe "Asynchronous interactions"
        [ test "initial status cannot erase recovered operation feedback" <|
            \_ ->
                let
                    recovered =
                        Main.update (Recovered "intent" (Ok operation)) initial |> Tuple.first

                    observed =
                        Main.update (Status (Ok dashboard)) recovered |> Tuple.first
                in
                Expect.equal recovered.notice observed.notice
        , test "uncertain server errors retain the original intent" <|
            \_ ->
                let
                    pending =
                        { initial | uncertain = Just "original-intent" }

                    after =
                        Main.update (Submitted (Err (Http.BadStatus 503))) pending |> Tuple.first
                in
                Expect.equal (Just "original-intent") after.uncertain
        , test "definite admission rejection clears the pending intent" <|
            \_ ->
                let
                    pending =
                        { initial | uncertain = Just "original-intent" }

                    after =
                        Main.update (Submitted (Err (Http.BadStatus 409))) pending |> Tuple.first
                in
                Expect.equal Nothing after.uncertain
        ]
