import SwiftUI

struct RootView: View {
    @Environment(WalletStore.self) private var store

    var body: some View {
        Group {
            switch store.phase {
            case .onboarding: OnboardingView()
            case .locked: UnlockView()
            case .unlocked: HomeView()
            }
        }
        .alert("Error", isPresented: .constant(store.errorMessage != nil)) {
            Button("OK") { store.errorMessage = nil }
        } message: { Text(store.errorMessage ?? "") }
    }
}

struct OnboardingView: View {
    @Environment(WalletStore.self) private var store
    @State private var password = ""
    @State private var phrase = ""
    @State private var words: [String] = []
    @State private var restoring = false

    var body: some View {
        NavigationStack {
            Form {
                if words.isEmpty {
                    Section("Contraseña") {
                        SecureField("Contraseña", text: $password)
                    }
                    if restoring {
                        Section("Frase de recuperación (12 palabras)") {
                            TextField("palabra1 palabra2 …", text: $phrase, axis: .vertical)
                                .textInputAutocapitalization(.never).autocorrectionDisabled()
                        }
                    }
                    Section {
                        Button(restoring ? "Restaurar billetera" : "Crear billetera") {
                            Task {
                                if restoring { await store.restore(phrase: phrase, password: password) }
                                else { words = await store.create(password: password) }
                            }
                        }
                        .disabled(password.count < 8 || store.isBusy)
                        Button(restoring ? "Prefiero crear una nueva" : "Ya tengo una frase") { restoring.toggle() }
                    } footer: { Text("Mínimo 8 caracteres.") }
                } else {
                    Section {
                        ForEach(Array(words.enumerated()), id: \.offset) { i, w in
                            Text("\(i + 1). \(w)").monospaced()
                        }
                    } header: { Text("Anota estas palabras en papel") } footer: { Text("Quien tenga esta frase controla tus fondos. No la compartas ni la captures.") }
                    Section { Button("Ya la guardé") { Task { await store.finishOnboarding() } } }
                }
            }
            .navigationTitle("Billetera")
        }
    }
}

struct UnlockView: View {
    @Environment(WalletStore.self) private var store
    @State private var password = ""

    var body: some View {
        VStack(spacing: 16) {
            Image(systemName: "lock.fill").font(.largeTitle)
            SecureField("Contraseña", text: $password).textFieldStyle(.roundedBorder)
            Button("Desbloquear") { Task { await store.unlock(password: password) } }
                .buttonStyle(.borderedProminent).disabled(password.isEmpty || store.isBusy)
        }
        .padding()
    }
}

struct HomeView: View {
    @Environment(WalletStore.self) private var store

    var body: some View {
        NavigationStack {
            List {
                Section("Saldos (testnet)") {
                    LabeledContent("Bitcoin", value: "\(store.balances.btc) BTC")
                    if store.balances.btcPending != "0.00000000" { LabeledContent("Pendiente", value: "\(store.balances.btcPending) BTC") }
                    LabeledContent("USDC", value: store.balances.usdc)
                }
                Section {
                    NavigationLink("Recibir") { ReceiveView() }
                    NavigationLink("Enviar") { SendView() }
                }
            }
            .navigationTitle("Billetera")
            .toolbar { Button("Bloquear", systemImage: "lock") { store.lock() } }
            .refreshable { await store.refresh() }
        }
    }
}

struct ReceiveView: View {
    @Environment(WalletStore.self) private var store
    @State private var asset: Asset = .btc
    @State private var address = ""

    var body: some View {
        Form {
            Picker("Activo", selection: $asset) {
                ForEach(Asset.allCases) { Text($0.label).tag($0) }
            }.pickerStyle(.segmented)
            Section("Tu dirección") {
                Text(address).monospaced().textSelection(.enabled)
                ShareLink(item: address)
            }
        }
        .navigationTitle("Recibir")
        .task(id: asset) { address = await store.address(for: asset) }
    }
}

struct SendView: View {
    @Environment(WalletStore.self) private var store
    @State private var asset: Asset = .btc
    @State private var to = ""
    @State private var amount = ""
    @State private var txid: String?

    var body: some View {
        Form {
            Picker("Activo", selection: $asset) {
                ForEach(Asset.allCases) { Text($0.label).tag($0) }
            }.pickerStyle(.segmented)
            Section {
                TextField("Dirección destino", text: $to)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                TextField("Monto", text: $amount).keyboardType(.decimalPad)
            }
            Section {
                Button("Enviar") { Task { txid = await store.send(asset: asset, to: to, amount: amount) } }
                    .disabled(to.isEmpty || amount.isEmpty || store.isBusy)
            }
            if let txid { Section("Transacción") { Text(txid).monospaced().textSelection(.enabled) } }
        }
        .navigationTitle("Enviar")
    }
}
