import SwiftUI
import UIKit

/// Zima Desktop's light « Givré » look: cream glass cards, hairline edges, dark pill buttons.
enum ZimaStyle {
    static let background = LinearGradient(gradient: Gradient(colors: [Color(red: 0.94, green: 0.92, blue: 0.89), Color(red: 0.86, green: 0.83, blue: 0.79)]),
                                           startPoint: .top, endPoint: .bottom)
    static let glass = Color(red: 0.96, green: 0.94, blue: 0.92).opacity(0.94)
    static let track = Color.black.opacity(0.07)
    static let text = Color(red: 0.11, green: 0.11, blue: 0.09)
    static let muted = Color(red: 0.43, green: 0.40, blue: 0.37)
    static let primary = Color(red: 0.12, green: 0.11, blue: 0.10)
    static let green = Color(red: 0.19, green: 0.82, blue: 0.35).opacity(0.13)
    static let red = Color(red: 1, green: 0.27, blue: 0.23).opacity(0.15)
}

struct GlassSection<Content: View>: View {
    let title: String
    var description: String? = nil
    let content: Content

    init(_ title: String, description: String? = nil, @ViewBuilder content: () -> Content) {
        self.title = title
        self.description = description
        self.content = content()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(.system(size: 15, weight: .semibold)).foregroundColor(ZimaStyle.text)
            if let description = description {
                Text(description).font(.system(size: 12)).foregroundColor(ZimaStyle.muted).fixedSize(horizontal: false, vertical: true)
            }
            content
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(ZimaStyle.glass)
        .cornerRadius(22)
        .overlay(RoundedRectangle(cornerRadius: 22).stroke(Color.black.opacity(0.08), lineWidth: 1))
        .shadow(color: Color.black.opacity(0.12), radius: 12, x: 0, y: 4)
    }
}

struct Pill: View {
    let title: String
    var primary = false
    var enabled = true
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(title)
                .font(.system(size: 13, weight: .semibold))
                .foregroundColor(primary ? .white : ZimaStyle.text)
                .padding(.horizontal, 14).padding(.vertical, 8)
                .background(primary ? ZimaStyle.primary.opacity(enabled ? 1 : 0.35) : ZimaStyle.track)
                .cornerRadius(18)
        }
        .disabled(!enabled)
    }
}

struct Field: View {
    let placeholder: String
    @Binding var text: String
    var digits = false

    var body: some View {
        TextField(placeholder, text: $text)
            .keyboardType(digits ? .numberPad : .numbersAndPunctuation)
            .font(.system(size: 14, design: digits ? .monospaced : .default))
            .padding(.horizontal, 10).padding(.vertical, 8)
            .background(ZimaStyle.track)
            .cornerRadius(10)
    }
}

/// Picks files to send (iOS 13's UIDocumentPicker, in import mode: the app gets readable copies).
struct DocumentPicker: UIViewControllerRepresentable {
    let onPick: ([URL]) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(onPick: onPick) }

    func makeUIViewController(context: Context) -> UIDocumentPickerViewController {
        let picker = UIDocumentPickerViewController(documentTypes: ["public.item"], in: .import)
        picker.allowsMultipleSelection = true
        picker.delegate = context.coordinator
        return picker
    }

    func updateUIViewController(_ controller: UIDocumentPickerViewController, context: Context) {}

    final class Coordinator: NSObject, UIDocumentPickerDelegate {
        let onPick: ([URL]) -> Void
        init(onPick: @escaping ([URL]) -> Void) { self.onPick = onPick }
        func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) { onPick(urls) }
    }
}

private func t(_ key: String, _ args: CVarArg...) -> String {
    String(format: NSLocalizedString(key, comment: ""), arguments: args)
}

struct ContentView: View {
    @EnvironmentObject var link: LinkModel
    @State private var codes: [String: String] = [:]
    @State private var address = ""
    @State private var busy = false
    @State private var message: (ok: Bool, text: String)?
    @State private var removing: LinkDevice?
    @State private var sendTo: LinkDevice?
    @State private var files: [URL] = []
    private let tick = Timer.publish(every: 4, on: .main, in: .common).autoconnect()

    private func call(_ job: @escaping () -> String?, done: String?) {
        busy = true
        message = nil
        link.run(job) { error in
            busy = false
            if let error = error { message = (false, error) } else if let done = done { message = (true, done) }
        }
    }

    private func loadFiles() {
        let urls = (try? FileManager.default.contentsOfDirectory(at: LinkModel.inbox, includingPropertiesForKeys: [.contentModificationDateKey])) ?? []
        files = urls.filter { !$0.lastPathComponent.hasSuffix(".zima-part") }
            .sorted { (a, b) in
                let da = (try? a.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast
                let db = (try? b.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast
                return da > db
            }
            .prefix(30).map { $0 }
    }

    private func binding(_ key: String) -> Binding<String> {
        Binding(get: { codes[key] ?? "" }, set: { codes[key] = String($0.filter(\.isNumber).prefix(6)) })
    }

    var body: some View {
        ZStack(alignment: .top) {
            ZimaStyle.background.edgesIgnoringSafeArea(.all)
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    Text("Zima Link").font(.system(size: 28, weight: .semibold)).foregroundColor(ZimaStyle.text).padding(.top, 8)
                    Text(t("intro")).font(.system(size: 13)).foregroundColor(ZimaStyle.text)
                        .padding(10).background(ZimaStyle.green).cornerRadius(14).fixedSize(horizontal: false, vertical: true)
                    if let m = message {
                        Text(m.text).font(.system(size: 13)).foregroundColor(ZimaStyle.text)
                            .padding(10).frame(maxWidth: .infinity, alignment: .leading)
                            .background(m.ok ? ZimaStyle.green : ZimaStyle.red).cornerRadius(14)
                    }
                    if !link.ready {
                        GlassSection("Zima Link", description: link.error.map { $0 == "Zima Link is starting" ? t("starting") : t("unavailable", $0) } ?? t("starting")) { EmptyView() }
                    } else {
                        sections
                    }
                }
                .padding(16)
            }
            if let banner = link.banner {
                Text(banner).font(.system(size: 14, weight: .semibold)).foregroundColor(ZimaStyle.text)
                    .padding(.horizontal, 16).padding(.vertical, 12)
                    .background(ZimaStyle.glass).cornerRadius(20).shadow(radius: 8)
                    .padding(.top, 8)
                    .id(banner)
                    .onTapGesture { link.banner = nil }
                    .onAppear { DispatchQueue.main.asyncAfter(deadline: .now() + 4) { link.banner = nil } }
            }
        }
        .onAppear { link.refresh(); loadFiles() }
        .onDisappear { link.run({ LinkCore.hideCode() }, done: { _ in }) }
        .onReceive(tick) { _ in link.refresh(); loadFiles() }
        .sheet(item: $sendTo) { device in
            DocumentPicker { urls in
                sendTo = nil
                guard !urls.isEmpty, let json = try? JSONSerialization.data(withJSONObject: urls.map { $0.path }),
                      let list = String(data: json, encoding: .utf8) else { return }
                call({ LinkCore.sendFiles(device.id, list) }, done: t("sent", device.name))
            }
        }
        .alert(isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } })) {
            let d = removing!
            return Alert(title: Text(t("remove_confirm", d.name)),
                         primaryButton: .destructive(Text(t("remove"))) { call({ LinkCore.remove(d.id) }, done: nil) },
                         secondaryButton: .cancel(Text(t("cancel"))))
        }
    }

    private var sections: some View {
        VStack(alignment: .leading, spacing: 12) {
            GlassSection(t("this_device")) {
                Text(link.name).font(.system(size: 14)).foregroundColor(ZimaStyle.text)
                Text("iOS · " + t("fingerprint", link.fingerprint)).font(.system(size: 12)).foregroundColor(ZimaStyle.muted)
                if let a = link.address {
                    Text(t("address", a)).font(.system(size: 12)).foregroundColor(ZimaStyle.muted).fixedSize(horizontal: false, vertical: true)
                }
            }

            GlassSection(t("pair_title"), description: t("code_hint")) {
                HStack(spacing: 12) {
                    if let code = link.code {
                        Text(code).font(.system(size: 32, weight: .semibold, design: .monospaced)).foregroundColor(ZimaStyle.text)
                        Pill(title: t("hide")) { link.run({ LinkCore.hideCode() }, done: { _ in }) }
                    } else {
                        Pill(title: t("show_code"), primary: true) { link.run({ LinkCore.showCode() }, done: { _ in }) }
                    }
                }
            }

            GlassSection(t("nearby"), description: t(link.nearby.contains(where: { !$0.paired }) ? "nearby_hint" : "nearby_empty")) {
                ForEach(link.nearby.filter { !$0.paired }) { n in
                    HStack {
                        VStack(alignment: .leading) {
                            Text(n.name).font(.system(size: 14)).foregroundColor(ZimaStyle.text)
                            Text(kindLabel[n.kind] ?? n.kind).font(.system(size: 12)).foregroundColor(ZimaStyle.muted)
                        }
                        Spacer()
                        Field(placeholder: t("code"), text: binding(n.id), digits: true).frame(width: 90)
                        Pill(title: t("pair"), primary: true, enabled: !busy && (codes[n.id] ?? "").count == 6) {
                            let code = codes[n.id] ?? ""
                            call({ LinkCore.pair(n.id, code) }, done: t("paired_ok"))
                        }
                    }
                }
                Text(t("by_address")).font(.system(size: 14)).foregroundColor(ZimaStyle.text).padding(.top, 6)
                Text(t("by_address_hint")).font(.system(size: 12)).foregroundColor(ZimaStyle.muted)
                HStack {
                    Field(placeholder: "192.168.1.20:52000", text: $address)
                    Field(placeholder: t("code"), text: binding("address"), digits: true).frame(width: 90)
                    Pill(title: t("pair"), primary: true, enabled: !busy && !address.isEmpty && (codes["address"] ?? "").count == 6) {
                        let target = address.trimmingCharacters(in: .whitespaces)
                        let code = codes["address"] ?? ""
                        call({ LinkCore.pair(target, code) }, done: t("paired_ok"))
                    }
                }
            }

            GlassSection(t("paired_devices"), description: link.devices.isEmpty ? t("paired_empty") : nil) {
                ForEach(link.devices) { d in
                    VStack(alignment: .leading, spacing: 4) {
                        Text(d.name).font(.system(size: 14)).foregroundColor(ZimaStyle.text)
                        Text([kindLabel[d.kind] ?? d.kind,
                              link.nearby.contains(where: { $0.id == d.id }) ? t("online") : nil,
                              DateFormatter.localizedString(from: d.joinedAt, dateStyle: .medium, timeStyle: .none),
                              d.fingerprint].compactMap { $0 }.joined(separator: " · "))
                            .font(.system(size: 12)).foregroundColor(ZimaStyle.muted)
                        HStack(spacing: 8) {
                            if d.features.contains("files") { Pill(title: t("send_files"), enabled: !busy) { sendTo = d } }
                            if d.features.contains("clipboard") {
                                Pill(title: t("send_clipboard"), enabled: !busy) {
                                    if let text = UIPasteboard.general.string, !text.isEmpty {
                                        call({ LinkCore.sendText(d.id, text) }, done: t("sent", d.name))
                                    } else {
                                        message = (false, t("clipboard_empty"))
                                    }
                                }
                            }
                            Pill(title: t("remove"), enabled: !busy) { removing = d }
                        }
                    }
                    .padding(.vertical, 6)
                }
            }

            GlassSection(t("received"), description: files.isEmpty ? t("received_empty") : t("received_hint")) {
                ForEach(files, id: \.self) { f in
                    Button(action: {
                        // The Files app, at this file (received files live in Zima Link's own folder there).
                        if let url = URL(string: "shareddocuments://" + f.path) { UIApplication.shared.open(url) }
                    }) {
                        Text(f.lastPathComponent).font(.system(size: 14)).foregroundColor(ZimaStyle.text)
                    }
                    .padding(.vertical, 4)
                }
            }
        }
    }
}
