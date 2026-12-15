import SwiftUI
import VisionKit

/// 最初の起動とつなぎ直しの画面。QR を読むか、`mdeck app pair` のリンクを貼る
struct PairView: View {
    @Binding var notice: String?
    let onPaired: (Pairing) -> Void

    @State private var link = ""
    @State private var scanning = false
    private let canScan = DataScannerViewController.isSupported

    var body: some View {
        GeometryReader { geo in
        ScrollView {
            VStack(spacing: 28) {
                VStack(spacing: 12) {
                    Image("Mark")
                        .resizable()
                        .frame(width: 76, height: 76)
                        .accessibilityHidden(true)
                    Text("MornDeckApp")
                        .font(.largeTitle.bold())
                    Text(L.tagline)
                        .font(.body)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                }

                VStack(alignment: .leading, spacing: 14) {
                    Text(L.stepsTitle)
                        .font(.headline)
                    step(1, L.step1)
                    step(2, L.step2)
                }
                .padding(20)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(.background, in: RoundedRectangle(cornerRadius: 16))

                VStack(spacing: 14) {
                    if canScan {
                        Button {
                            scanning = true
                        } label: {
                            Label(L.scan, systemImage: "qrcode.viewfinder")
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.borderedProminent)
                        .controlSize(.large)
                    }

                    VStack(alignment: .leading, spacing: 8) {
                        Text(canScan ? L.pasteHint : L.paste)
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                        HStack(spacing: 10) {
                            TextField(L.linkPlaceholder, text: $link)
                                .textContentType(.URL)
                                .keyboardType(.URL)
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()
                                .submitLabel(.go)
                                .onSubmit(connect)
                                .padding(.horizontal, 12)
                                .frame(minHeight: 44)
                                .background(.background, in: RoundedRectangle(cornerRadius: 10))
                            PasteButton(payloadType: String.self) { items in
                                guard let s = items.first else { return }
                                Task { @MainActor in
                                    link = s
                                    connect()
                                }
                            }
                            .labelStyle(.iconOnly)
                            .buttonBorderShape(.roundedRectangle(radius: 10))
                            .controlSize(.large)
                        }
                        Button(action: connect) {
                            Text(L.connect).frame(maxWidth: .infinity)
                        }
                            .buttonStyle(.bordered)
                            .controlSize(.large)
                            .frame(maxWidth: .infinity)
                            .disabled(link.trimmingCharacters(in: .whitespaces).isEmpty)
                    }
                }

                if let notice {
                    Text(notice)
                        .font(.callout)
                        .foregroundStyle(.red)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            .padding(.horizontal, 24)
            .padding(.vertical, 32)
            .frame(maxWidth: 480)
            // 背の高い画面では上下の真ん中に置く
            .frame(maxWidth: .infinity, minHeight: geo.size.height)
        }
        }
        .background(Color(.systemGroupedBackground))
        .scrollDismissesKeyboard(.interactively)
        .sheet(isPresented: $scanning) {
            ScannerSheet { found in
                scanning = false
                link = ""
                handle(found)
            }
        }
    }

    private func step(_ n: Int, _ text: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Text("\(n)")
                .font(.subheadline.bold())
                .foregroundStyle(.white)
                .frame(width: 24, height: 24)
                .background(Color.accentColor, in: Circle())
                .alignmentGuide(.firstTextBaseline) { $0[VerticalAlignment.center] + 5 }
            Text(text)
                .font(.subheadline)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private func connect() {
        handle(link)
    }

    private func handle(_ text: String) {
        guard let p = Pairing(link: text) else {
            notice = L.badLink
            return
        }
        onPaired(p)
    }
}

/// QR を見つけたら最初の 1 つを返す
struct ScannerSheet: View {
    let onFound: (String) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Group {
                if DataScannerViewController.isAvailable {
                    Scanner(onFound: onFound)
                        .ignoresSafeArea()
                } else {
                    Text(L.cameraUnavailable)
                        .padding()
                }
            }
            .navigationTitle(L.scanTitle)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(L.cancel) { dismiss() }
                }
            }
        }
    }
}

private struct Scanner: UIViewControllerRepresentable {
    let onFound: (String) -> Void

    func makeUIViewController(context: Context) -> DataScannerViewController {
        let vc = DataScannerViewController(
            recognizedDataTypes: [.barcode(symbologies: [.qr])],
            qualityLevel: .balanced,
            isHighlightingEnabled: true
        )
        vc.delegate = context.coordinator
        try? vc.startScanning()
        return vc
    }

    func updateUIViewController(_ vc: DataScannerViewController, context: Context) {}

    func makeCoordinator() -> Coordinator {
        Coordinator(onFound: onFound)
    }

    final class Coordinator: NSObject, DataScannerViewControllerDelegate {
        let onFound: (String) -> Void
        private var done = false

        init(onFound: @escaping (String) -> Void) {
            self.onFound = onFound
        }

        func dataScanner(_ scanner: DataScannerViewController, didAdd items: [RecognizedItem], allItems: [RecognizedItem]) {
            guard !done else { return }
            for case let .barcode(code) in items {
                if let s = code.payloadStringValue {
                    done = true
                    scanner.stopScanning()
                    onFound(s)
                    return
                }
            }
        }
    }
}
