import SwiftUI
import UserNotifications

private final class AppNotifications: NSObject, UNUserNotificationCenterDelegate {
    static let shared = AppNotifications()
    func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification,
                                withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void) {
        completionHandler([.banner, .sound])
    }
}

@main
struct MornDeckApp: App {
    init() {
        UNUserNotificationCenter.current().delegate = AppNotifications.shared
    }
    var body: some Scene {
        WindowGroup {
            RootView()
        }
    }
}

/// つないだ後は Mac の mdeck app の画面 (/mdeck) をそのまま出す。つなぐ前とトークンが合わないときはペアリングの画面
struct RootView: View {
    @State private var pairing = Pairing.load()
    @State private var notice: String?

    init() {
        #if DEBUG
        // シミュレーターで確かめる用 (Debug ビルドだけ)。simctl launch の SIMCTL_CHILD_MORNDECK_PAIR_LINK で渡す
        if let link = ProcessInfo.processInfo.environment["MORNDECK_PAIR_LINK"], let p = Pairing(link: link) {
            try? p.save()
            _pairing = State(initialValue: p)
        }
        #endif
    }

    var body: some View {
        Group {
            if let pairing {
                DeckView(pairing: pairing, tab: Self.startTab) { reason in
                    Pairing.forget()
                    notice = reason
                    self.pairing = nil
                }
            } else {
                PairView(notice: $notice) { use($0) }
            }
        }
        .onOpenURL { url in
            guard let p = Pairing(link: url.absoluteString) else {
                notice = L.badLink
                return
            }
            use(p)
        }
    }

    /// 最初に開くタブ (Debug ビルドで MORNDECK_TAB)
    private static var startTab: String? {
        #if DEBUG
        ProcessInfo.processInfo.environment["MORNDECK_TAB"]
        #else
        nil
        #endif
    }

    private func use(_ p: Pairing) {
        do {
            try p.save()
            notice = nil
            pairing = p
        } catch {
            notice = L.saveFailed
        }
    }
}
