import Foundation

/// Resolve a Waypoint string from this Swift package's localization bundle.
/// Positional `%1$@` placeholders let translators reorder dynamic values.
func waypointString(_ key: String, _ arguments: String...) -> String {
    let format = Bundle.module.localizedString(
        forKey: key,
        value: key,
        table: "Localizable"
    )
    var result = ""
    var cursor = format.startIndex

    while cursor < format.endIndex {
        if format[cursor] == "%" {
            let numberStart = format.index(after: cursor)
            var numberEnd = numberStart

            while numberEnd < format.endIndex, format[numberEnd].isNumber {
                numberEnd = format.index(after: numberEnd)
            }

            if numberEnd > numberStart,
               numberEnd < format.endIndex,
               format[numberEnd] == "$" {
                let markerIndex = format.index(after: numberEnd)
                if markerIndex < format.endIndex, format[markerIndex] == "@",
                   let position = Int(format[numberStart..<numberEnd]),
                   arguments.indices.contains(position - 1) {
                    result.append(arguments[position - 1])
                    cursor = format.index(after: markerIndex)
                    continue
                }
            }
        }

        result.append(format[cursor])
        cursor = format.index(after: cursor)
    }

    return result
}
