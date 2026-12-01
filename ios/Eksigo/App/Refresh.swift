import SwiftUI
import UIKit

extension View {
    /// Pull to refresh for a page's scroll view. Put it on the scroll view and `refreshSpinnerFix()` on its content.
    /// The work runs to its end even when you leave the tab halfway (a refresh cut off there left its feeds marked as
    /// failed).
    func pullToRefresh(_ action: @escaping () async -> Void) -> some View {
        refreshable {
            Refreshes.count += 1
            await Task { await action() }.value
            Refreshes.count -= 1
        }
    }

    /// Leaving a tab while its pull-to-refresh spinner was still showing left the spinner stuck at the top when you
    /// came back. When the page is back on screen and no refresh is running, this puts the spinner away.
    func refreshSpinnerFix() -> some View {
        background(RefreshSpinnerFix().frame(width: 0, height: 0).accessibilityHidden(true))
    }
}

private struct RefreshSpinnerFix: UIViewRepresentable {
    func makeUIView(context: Context) -> Probe { Probe() }
    func updateUIView(_ view: Probe, context: Context) {}

    final class Probe: UIView {
        override func didMoveToWindow() {
            super.didMoveToWindow()
            guard window != nil else { return }
            // Once the tab's switch has settled: a refresh started on purpose has moved the page down by then.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) { [weak self] in self?.settle() }
        }

        private func settle() {
            guard window != nil, let scroll = enclosingScrollView, let control = scroll.refreshControl,
                  control.isRefreshing, !scroll.isTracking, !scroll.isDragging, !Refreshes.running else { return }
            control.endRefreshing()
        }

        private var enclosingScrollView: UIScrollView? {
            var v = superview
            while let s = v {
                if let scroll = s as? UIScrollView { return scroll }
                v = s.superview
            }
            return nil
        }
    }
}

/// Whether a pull-to-refresh is still at work anywhere, so a spinner that's honestly turning is left alone.
@MainActor enum Refreshes {
    static var count = 0
    static var running: Bool { count > 0 }
}
