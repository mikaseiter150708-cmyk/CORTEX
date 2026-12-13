// Can a program other than CORTEX.app read the app key's keychain item without anyone noticing
// (D-109)? Or the service's own key (D-117)? Asks the login keychain with its prompts switched off:
// a silent read must fail.
//   swiftc -O scripts/kc_probe.swift -o target/kc_probe
//   target/kc_probe read <account> [service]     the status of a silent read (0 = it was read)
//   target/kc_probe exists <account> [service]   whether the item is there (attributes only)
//   target/kc_probe delete <account> [service]   removes the item (prompts off) — what any program
//                                                of the user can do to a login-keychain item
// <service> is "CORTEX app key" unless given (the service's: "CORTEX service key").
import Foundation
import Security

let args = CommandLine.arguments
guard args.count == 3 || args.count == 4 else { exit(2) }
let service = args.count == 4 ? args[3] : "CORTEX app key"
let account = args[2]
SecKeychainSetUserInteractionAllowed(false)
switch args[1] {
case "read":
    var len: UInt32 = 0
    var data: UnsafeMutableRawPointer?
    let st = SecKeychainFindGenericPassword(nil, UInt32(service.utf8.count), service, UInt32(account.utf8.count), account, &len, &data, nil)
    if let d = data { SecKeychainItemFreeContent(nil, d) }
    print("silent read status \(st)\(st == 0 ? " (READ: \(len) bytes)" : "")")
case "exists":
    let q: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service,
                            kSecAttrAccount as String: account, kSecReturnAttributes as String: true]
    var out: CFTypeRef?
    print("item present: \(SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess)")
case "delete":
    let q: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service,
                            kSecAttrAccount as String: account]
    print("delete status \(SecItemDelete(q as CFDictionary))")
default:
    exit(2)
}
