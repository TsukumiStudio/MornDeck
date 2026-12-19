import SwiftUI

private let japanese = Locale.preferredLanguages.first?.hasPrefix("ja") == true
func label(_ ja: String, _ en: String) -> String { japanese ? ja : en }

// 監視先は標準のローカルサーバー。タブ名や作業フォルダを URL に含めない。
let webHome = URL(string: "http://localhost:8765/")!

struct Tab: Decodable, Identifiable, Equatable {
    let id: String
    let name, title, agent, cwd, state: String?
    let busy: Bool

    var webURL: URL {
        webHome.appending(queryItems: [URLQueryItem(name: "tab", value: id)])
    }

    var displayName: String {
        [name, title].compactMap { $0 }.first { !$0.isEmpty } ?? id
    }

    var help: String {
        var lines = [displayName, detail]
        if agent != nil, let title, !title.isEmpty, title != displayName { lines.append(title) }
        return lines.joined(separator: "\n")
    }

    var detail: String {
        let tool = switch agent {
        case "claude": "Claude"
        case "codex": "Codex"
        case "copilot": "Copilot"
        case nil: label("シェル", "Shell")
        default: agent ?? ""
        }
        let folder = cwd.map { ($0 as NSString).lastPathComponent }
        return [tool, folder].compactMap { $0 }.joined(separator: "  ·  ")
    }

    var phase: Phase {
        switch state {
        case "auth_required": return .login
        case "blocked": return .blocked
        case "waiting": return .waiting
        case "working": return .working
        default: break
        }
        if busy { return .working }
        switch state {
        case "starting": return .starting
        case "done": return .done
        case "idle", nil: return .idle
        default: return .unknown
        }
    }
}

enum Phase: Int {
    case login, blocked, waiting, working, starting, done, idle, unknown

    var needsAction: Bool { self == .login || self == .blocked || self == .waiting }
    var title: String {
        switch self {
        case .login: label("要ログイン", "Sign in")
        case .blocked: label("起動時の確認", "Setup")
        case .waiting: label("回答待ち", "Waiting")
        case .working: label("作業中", "Working")
        case .starting: label("起動中", "Starting")
        case .done: label("完了", "Done")
        case .idle: label("待機中", "Idle")
        case .unknown: label("不明", "Unknown")
        }
    }
    var symbol: String {
        switch self {
        case .login: "key"
        case .blocked: "exclamationmark.circle"
        case .waiting: "questionmark.bubble"
        case .working: "play.fill"
        case .starting: "hourglass"
        case .done: "checkmark.circle"
        case .idle: "pause.circle"
        case .unknown: "questionmark.circle"
        }
    }
}

enum Scope: CaseIterable {
    case all, working, attention

    var title: String {
        switch self {
        case .all: label("すべて", "All")
        case .working: Phase.working.title
        case .attention: label("要確認", "Needs input")
        }
    }

    func matches(_ tab: Tab) -> Bool {
        switch self {
        case .all: true
        case .working: tab.phase == .working
        case .attention: tab.phase.needsAction
        }
    }
}

struct Sessions: Decodable, Equatable {
    let tabs: [Tab]

    func count(_ scope: Scope) -> Int { tabs.filter(scope.matches).count }

    func rows(_ scope: Scope, query: String) -> [Tab] {
        tabs.filter {
            scope.matches($0) && (query.isEmpty || $0.displayName.localizedCaseInsensitiveContains(query)
                || $0.detail.localizedCaseInsensitiveContains(query))
        }.sorted { $0.phase.rawValue < $1.phase.rawValue }
    }
}

final class Snapshot: ObservableObject {
    // nil は接続済みだが一覧が取れない状態。前回の件数を現在の値として見せない。
    @Published var sessions: Sessions?
}

struct Panel: View {
    @ObservedObject var snapshot: Snapshot
    @State private var scope = Scope.all
    @State private var query = ""
    @Environment(\.colorScheme) private var scheme
    private let edge: CGFloat = 16
    private let gap: CGFloat = 8

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Link(destination: webHome) {
                    Text("MornDeck").font(.title3.weight(.semibold))
                }.buttonStyle(.plain).help(label("Web で一覧を開く", "Open in browser"))
                Spacer()
                if let sessions = snapshot.sessions {
                    Text(label("\(sessions.tabs.count) セッション", "\(sessions.tabs.count) sessions"))
                        .foregroundStyle(.secondary).monospacedDigit()
                }
            }.padding([.top, .horizontal], edge)
            if let sessions = snapshot.sessions {
                let rows = sessions.rows(scope, query: query)
                VStack(spacing: gap) {
                    Picker(label("表示", "Show"), selection: $scope) {
                        ForEach(Scope.allCases, id: \.self) { item in
                            Text("\(item.title)  \(sessions.count(item))").tag(item)
                        }
                    }.labelsHidden().pickerStyle(.segmented).controlSize(.large)
                    HStack(spacing: gap) {
                        Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                        TextField(label("タブ名・エージェント・フォルダ", "Tab, agent or folder"), text: $query)
                            .textFieldStyle(.plain)
                        if !query.isEmpty {
                            Button { query = "" } label: {
                                Image(systemName: "xmark.circle.fill")
                            }.buttonStyle(.borderless).accessibilityLabel(label("検索を消去", "Clear search"))
                        }
                    }
                    .padding(gap)
                    .background(.quaternary, in: RoundedRectangle(cornerRadius: gap))
                }.padding(edge)
                Divider()
                if rows.isEmpty {
                    Text(query.isEmpty ? label("該当するセッションはありません", "No matching sessions")
                        : label("検索結果はありません", "No search results"))
                        .foregroundStyle(.secondary).frame(maxWidth: .infinity, minHeight: 90)
                } else {
                    ScrollView {
                        LazyVStack(spacing: 0) {
                            ForEach(rows) { tab in
                                Link(destination: tab.webURL) {
                                    row(tab).contentShape(Rectangle())
                                }.buttonStyle(.plain)
                                    .help(label("Web でタブを開く", "Open tab in browser") + "\n" + tab.help)
                                if tab.id != rows.last?.id { Divider() }
                            }
                        }.padding(.horizontal, edge)
                    }.frame(height: CGFloat(min(7, rows.count)) * 56)
                }
            } else {
                Label(label("バックエンドから応答がありません", "Backend is not responding"),
                      systemImage: "exclamationmark.triangle")
                    .padding(edge)
            }
        }.frame(width: 376)
    }

    private func tint(_ phase: Phase) -> Color {
        if phase.needsAction { return scheme == .dark ? .yellow : Color(red: 0.58, green: 0.29, blue: 0) }
        if phase == .working { return scheme == .dark ? .cyan : Color(red: 0, green: 0.34, blue: 0.70) }
        return .secondary
    }

    private func row(_ tab: Tab) -> some View {
        HStack(spacing: gap) {
            VStack(alignment: .leading, spacing: 3) {
                Text(verbatim: tab.displayName).fontWeight(.medium)
                Text(verbatim: tab.detail).font(.callout).foregroundStyle(.secondary)
            }.lineLimit(1).truncationMode(.middle)
            Spacer(minLength: gap)
            HStack(spacing: 5) {
                Image(systemName: tab.phase.symbol).accessibilityHidden(true)
                Text(tab.phase.title)
            }.font(.callout).fixedSize()
                .foregroundStyle(tint(tab.phase))
        }.frame(height: 55).accessibilityElement(children: .combine)
    }
}
