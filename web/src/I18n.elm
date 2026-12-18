module I18n exposing (Language(..), code, dir, fromCode, pick)


type Language
    = English
    | Arabic


fromCode : String -> Language
fromCode value =
    if value == "ar" then
        Arabic

    else
        English


code : Language -> String
code language =
    pick language "en" "ar"


dir : Language -> String
dir language =
    pick language "ltr" "rtl"


pick : Language -> a -> a -> a
pick language english arabic =
    case language of
        English ->
            english

        Arabic ->
            arabic
