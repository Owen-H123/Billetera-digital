import SwiftUI

@main
struct BilleteraApp: App {
    @State private var store = WalletStore(service: try! RustWalletService())

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(store)
        }
    }
}
