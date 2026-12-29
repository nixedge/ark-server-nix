module Api exposing (failure, get, post)

import Http
import Json.Decode as D
import Json.Encode as E


get : String -> D.Decoder a -> (Result Http.Error a -> msg) -> Cmd msg
get path decoder tagger =
    Http.request { method = "GET", headers = [], url = "/api/v1/" ++ path, body = Http.emptyBody, expect = Http.expectJson tagger decoder, timeout = Just 35000, tracker = Nothing }


post : String -> E.Value -> D.Decoder a -> (Result Http.Error a -> msg) -> Cmd msg
post path body decoder tagger =
    Http.request { method = "POST", headers = [ Http.header "X-Ark-Control" "1" ], url = "/api/v1/" ++ path, body = Http.jsonBody body, expect = Http.expectJson tagger decoder, timeout = Just 35000, tracker = Nothing }


failure : Http.Error -> String
failure error =
    case error of
        Http.BadStatus 409 ->
            "State changed or an operation overlaps. Refresh and review a new confirmation."

        Http.BadStatus 410 ->
            "Confirmation expired. Review a new confirmation."

        Http.BadStatus 403 ->
            "This browser origin is not configured for control."

        Http.BadStatus 503 ->
            "Control service unavailable or observations are stale."

        Http.BadStatus status ->
            "Request failed (" ++ String.fromInt status ++ "). Check the operation history."

        Http.Timeout ->
            "Request timed out. Check operation history before issuing another action."

        Http.NetworkError ->
            "Connection lost. Check operation history before issuing another action."

        Http.BadBody _ ->
            "Unexpected response from the control service."

        Http.BadUrl _ ->
            "Invalid control service URL."
