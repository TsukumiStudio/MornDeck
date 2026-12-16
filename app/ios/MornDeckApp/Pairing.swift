import Foundation
import Security

/// `mdeck app` が出すリンク (`https://<host>/mdeck/#token=<16 進 64 文字>`) の中身。
/// `morndeckapp://pair?link=<そのリンク>` (QR をカメラで読んだときにアプリで開く形) も受ける
struct Pairing: Equatable, Codable {
    var url: URL
    var local: URL?
    var pin: String?
    let token: String

    init(url: URL, token: String) {
        self.url = url
        self.token = token
    }

    init?(link raw: String) {
        // 端末の幅で折り返したリンクをコピーすると、途中に改行や空白が入る
        var s = raw.components(separatedBy: .whitespacesAndNewlines).joined()
        if let c = URLComponents(string: s), c.scheme == "morndeckapp" {
            guard let inner = c.queryItems?.first(where: { $0.name == "link" })?.value else { return nil }
            s = inner
        }
        guard var c = URLComponents(string: s), c.scheme == "https", let host = c.host, !host.isEmpty,
              let fragment = c.fragment,
              let r = fragment.range(of: "token=[0-9a-fA-F]{64}", options: .regularExpression)
        else { return nil }
        token = String(fragment[r].dropFirst("token=".count))
        let params = URLComponents(string: "?" + fragment)?.queryItems
        if let addr = params?.first(where: { $0.name == "lan" })?.value {
            guard let digest = params?.first(where: { $0.name == "pin" })?.value,
                  digest.range(of: "^[0-9a-f]{64}$", options: .regularExpression) != nil,
                  addr.range(of: "^[A-Za-z0-9.-]+:8766$", options: .regularExpression) != nil,
                  let endpoint = URL(string: "https://\(addr.lowercased())/mdeck/") else { return nil }
            local = endpoint
            pin = digest
        }
        c.fragment = nil
        c.query = nil
        if c.path.hasSuffix("/index.html") { c.path.removeLast("index.html".count) }
        if !c.path.hasSuffix("/") { c.path += "/" }
        guard let u = c.url else { return nil }
        url = (u.host?.lowercased() == local?.host && u.port == local?.port) ? (local ?? u) : u
    }

    /// 端末の中だけに置く (iCloud のキーチェーンへは同期しない)
    func save() throws {
        try Keychain.save(JSONEncoder().encode(self))
    }

    static func load() -> Pairing? {
        Keychain.load().flatMap { try? JSONDecoder().decode(Pairing.self, from: $0) }
    }

    static func forget() {
        Keychain.delete()
    }
}

enum Keychain {
    private static let query: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: "com.matsufriends.MornDeckApp",
        kSecAttrAccount as String: "pairing",
    ]

    struct Failure: Error {
        let status: OSStatus
    }

    static func save(_ data: Data) throws {
        delete()
        var q = query
        q[kSecValueData as String] = data
        q[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let status = SecItemAdd(q as CFDictionary, nil)
        guard status == errSecSuccess else { throw Failure(status: status) }
    }

    static func load() -> Data? {
        var q = query
        q[kSecReturnData as String] = true
        q[kSecMatchLimit as String] = kSecMatchLimitOne
        var out: AnyObject?
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess else { return nil }
        return out as? Data
    }

    static func delete() {
        SecItemDelete(query as CFDictionary)
    }
}
