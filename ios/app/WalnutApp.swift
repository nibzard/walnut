import SwiftUI

@main
struct WalnutApp: App {
    @StateObject private var store = NutStore()

    var body: some Scene {
        WindowGroup {
            MainView(store: store)
                .task {
                    await store.load()
                    let info = ProcessInfo.processInfo
                    if info.arguments.contains("verify")
                        || info.arguments.contains("--verify")
                        || info.environment["WALNUT_VERIFY"] == "1"
                    {
                        await store.runSelfVerification()
                    }
                }
        }
    }
}
