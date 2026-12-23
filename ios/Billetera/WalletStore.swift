import Foundation
import Observation

@MainActor
@Observable
final class WalletStore {
    enum Phase { case onboarding, locked, unlocked }

    var phase: Phase = .onboarding
    var balances = Balances(btc: "—", btcPending: "0.00000000", usdc: "—")
    var errorMessage: String?
    var isBusy = false

    private let service: WalletService
    init(service: WalletService) {
        self.service = service
        phase = service.hasWallet ? .locked : .onboarding
    }

    func create(password: String) async -> [String] {
        await run { try await self.service.createWallet(password: password) } ?? []
    }

    func finishOnboarding() async { phase = .unlocked; await refresh() }

    func restore(phrase: String, password: String) async {
        if await run({ try await self.service.restoreWallet(phrase: phrase, password: password) }) != nil {
            await finishOnboarding()
        }
    }

    func unlock(password: String) async {
        if await run({ try await self.service.unlock(password: password) }) != nil {
            phase = .unlocked
            await refresh()
        }
    }

    func lock() { phase = .locked; Task { await service.lock() } }

    func refresh() async {
        if let b = await run({ try await self.service.balances() }) { balances = b }
    }

    func address(for asset: Asset) async -> String {
        await run { try await self.service.receiveAddress(for: asset) } ?? ""
    }

    func send(asset: Asset, to address: String, amount: String) async -> String? {
        let tx = await run { try await self.service.send(asset: asset, to: address, amount: amount) }
        if tx != nil { await refresh() }
        return tx
    }

    private func run<T>(_ op: () async throws -> T) async -> T? {
        isBusy = true; errorMessage = nil
        defer { isBusy = false }
        do { return try await op() } catch { errorMessage = Self.message(for: error); return nil }
    }

    private static func message(for error: Error) -> String {
        switch error as? WalletError {
        case .Failed(let message): message
        case .Locked: "La billetera está bloqueada."
        case .WrongPassword: "Contraseña incorrecta."
        case nil: error.localizedDescription
        }
    }
}
