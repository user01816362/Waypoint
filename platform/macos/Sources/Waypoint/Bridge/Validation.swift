import CoreFoundation
import Foundation

extension CoreBridge {
    static func optionalString(_ value: Any?) throws -> String? {
        guard let value else { throw CoreBridgeError.invalidResponse }
        if value is NSNull { return nil }
        guard let string = value as? String else { throw CoreBridgeError.invalidResponse }
        return string
    }

    static func numericValue(_ value: Any?) -> NSNumber? {
        guard let number = value as? NSNumber,
              CFGetTypeID(number) != CFBooleanGetTypeID() else {
            return nil
        }
        return number
    }

    static func nonnegativeUInt64(_ value: Any?) -> UInt64? {
        guard let number = numericValue(value), number.int64Value >= 0 else { return nil }
        return number.uint64Value
    }

    static func nonnegativeInt(_ value: Any?) -> Int? {
        guard let number = numericValue(value),
              number.int64Value >= 0,
              number.int64Value <= Int64(Int.max) else {
            return nil
        }
        return number.intValue
    }

    static func isSHA256(_ value: String) -> Bool {
        value.utf8.count == 64
            && value.utf8.allSatisfy { byte in
                (48...57).contains(byte) || (65...70).contains(byte) || (97...102).contains(byte)
            }
    }
}
