import Foundation

/// Contrato entre la UI y el núcleo de la billetera.
protocol WalletService: Sendable {
    var hasWallet: Bool { get }
    func createWallet(password: String) async throws -> [String]   // frase de recuperación
    func restoreWallet(phrase: String, password: String) async throws
    func unlock(password: String) async throws
    func lock() async
    func balances() async throws -> Balances
    func receiveAddress(for asset: Asset) async throws -> String
    func send(asset: Asset, to address: String, amount: String) async throws -> String // id de tx
}

extension Asset: CaseIterable, Identifiable {
    public static let allCases: [Asset] = [.btc, .usdc]
    public var id: String { label }
    var label: String { self == .btc ? "BTC" : "USDC" }
}

/// Implementación real: usa el núcleo Rust (`wallet-core`) vía UniFFI.
/// Las llamadas de Rust son bloqueantes (red), así que corren fuera del hilo principal.
struct RustWalletService: WalletService {
    private let engine: WalletEngine

    init() throws {
        let dir = try FileManager.default.url(
            for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
        engine = try WalletEngine(dataDir: dir.path)
    }

    var hasWallet: Bool { engine.hasWallet() }

    func createWallet(password: String) async throws -> [String] {
        try await Task.detached { [engine] in try engine.create(password: password) }.value
    }
    func restoreWallet(phrase: String, password: String) async throws {
        try await Task.detached { [engine] in try engine.restore(phrase: phrase, password: password) }.value
    }
    func unlock(password: String) async throws {
        try await Task.detached { [engine] in try engine.unlock(password: password) }.value
    }
    func lock() async { engine.lock() }
    func balances() async throws -> Balances {
        try await Task.detached { [engine] in try engine.balances() }.value
    }
    func receiveAddress(for asset: Asset) async throws -> String {
        try await Task.detached { [engine] in try engine.receiveAddress(asset: asset) }.value
    }
    func send(asset: Asset, to address: String, amount: String) async throws -> String {
        try await Task.detached { [engine] in try engine.send(asset: asset, to: address, amount: amount) }.value
    }
}
