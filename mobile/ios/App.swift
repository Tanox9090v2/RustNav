// RustNav pour iPhone et iPad : onglets, favoris, historique, moteurs de recherche.
import UIKit
import WebKit

private let releases = "https://github.com/Tanox9090v2/RustNav/releases/latest"
private let engines: [(key: String, name: String, search: String)] = [
  ("duckduckgo", "DuckDuckGo", "https://duckduckgo.com/?q="),
  ("google", "Google", "https://www.google.com/search?q="),
  ("bing", "Bing", "https://www.bing.com/search?q="),
  ("brave", "Brave Search", "https://search.brave.com/search?q="),
  ("qwant", "Qwant", "https://www.qwant.com/?q="),
]

@main
final class AppDelegate: UIResponder, UIApplicationDelegate {
  var window: UIWindow?

  func application(_ application: UIApplication,
                   didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
    let window = UIWindow(frame: UIScreen.main.bounds)
    window.overrideUserInterfaceStyle = .dark
    window.rootViewController = BrowserController()
    window.makeKeyAndVisible()
    self.window = window
    return true
  }
}

struct Entry: Codable {
  let url: String
  let title: String
}

/// Un onglet : sa vue web n'existe que tant qu'il est affiché ou récemment utilisé.
final class Tab {
  var web: WKWebView?
  var url: URL?
  var title = ""
  var state: Any?
  var desktop = false
  var popup = false
  /// Fenêtre ouverte par script et encore reliée à son ouvreur (connexion OAuth, paiement).
  var linked = false
  weak var opener: Tab?
  var used = Date()
  var crashed = Date.distantPast
  var observations: [NSKeyValueObservation] = []
}

/// Vrai si la page ne doit pas être libérée : saisie en cours ou confirmation demandée avant de quitter.
private let busyScript = """
(function(){try{
if(window.onbeforeunload)return true;
function busy(d){
if([].some.call(d.querySelectorAll('audio,video'),function(m){return !m.paused&&!m.ended}))return true;
var a=d.activeElement;if(a&&a.isContentEditable&&a.textContent.trim())return true;
if([].some.call(d.querySelectorAll('input,textarea'),function(e){var t=e.type;
if(t==='hidden'||t==='submit'||t==='button'||t==='reset'||t==='image')return false;
if(t==='checkbox'||t==='radio')return e.checked!==e.defaultChecked;
return e.value!==e.defaultValue}))return true;
if([].some.call(d.querySelectorAll('select'),function(s){var o=[].slice.call(s.options);
return o.some(function(x){return x.defaultSelected})
?o.some(function(x){return x.selected!==x.defaultSelected}):s.selectedIndex>0}))return true;
return [].some.call(d.querySelectorAll('iframe'),function(f){
try{return f.contentDocument?busy(f.contentDocument):false}catch(e){return false}})}
return busy(document)}catch(e){return true}})()
"""

/// Au-delà de ce délai sans être affiché, un onglet est mis en veille.
private let idleDelay: TimeInterval = 15 * 60

final class BrowserController: UIViewController, UITextFieldDelegate, WKNavigationDelegate, WKUIDelegate,
  WKDownloadDelegate {
  private var tabs: [Tab] = []
  private var current = 0
  private let stage = UIView()
  private let address = UITextField()
  private let tabButton = UIButton(type: .system)
  private let menuButton = UIButton(type: .system)
  private let progress = UIProgressView(progressViewStyle: .bar)
  private var observation: NSKeyValueObservation?
  private var downloads: [ObjectIdentifier: (download: WKDownload, file: URL?)] = [:]
  private var sweep: Timer?
  private let maxLive = ProcessInfo.processInfo.physicalMemory < 3_000_000_000 ? 2 : 4
  private let store = UserDefaults.standard

  private var visible: WKWebView { wake(tabs[current]) }
  private var engine: Int { max(0, min(engines.count - 1, store.integer(forKey: "engine"))) }
  private var homeFile: URL? { Bundle.main.url(forResource: "home", withExtension: "html") }

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = UIColor(red: 18 / 255, green: 20 / 255, blue: 25 / 255, alpha: 1)
    buildUI()
    let saved = store.stringArray(forKey: "session") ?? []
    let titles = store.stringArray(forKey: "titles") ?? []
    let index = store.integer(forKey: "current")
    for (i, address) in saved.enumerated() {
      let tab = Tab()
      tab.url = URL(string: address)
      tab.title = i < titles.count ? titles[i] : ""
      tabs.append(tab)
    }
    if tabs.isEmpty { newTab(nil) } else { show(max(0, min(index, tabs.count - 1))) }
    NotificationCenter.default.addObserver(self, selector: #selector(saveSession),
                                           name: UIApplication.didEnterBackgroundNotification, object: nil)
    sweep = Timer.scheduledTimer(withTimeInterval: 5 * 60, repeats: true) { [weak self] _ in
      self?.suspendHidden(idleDelay)
    }
  }

  override func didReceiveMemoryWarning() {
    super.didReceiveMemoryWarning()
    suspendHidden(0)
  }

  private func buildUI() {
    let back = UIButton(type: .system)
    back.setTitle("\u{2039}", for: .normal)
    back.titleLabel?.font = .systemFont(ofSize: 30)
    back.accessibilityLabel = L("back")
    back.addTarget(self, action: #selector(goBack), for: .touchUpInside)

    address.placeholder = L("hint")
    address.borderStyle = .roundedRect
    address.keyboardType = .webSearch
    address.autocapitalizationType = .none
    address.autocorrectionType = .no
    address.clearButtonMode = .whileEditing
    address.returnKeyType = .go
    address.delegate = self

    tabButton.accessibilityLabel = L("tabs")
    tabButton.addTarget(self, action: #selector(showTabs), for: .touchUpInside)
    menuButton.setTitle("\u{22EF}", for: .normal)
    menuButton.titleLabel?.font = .systemFont(ofSize: 24)
    menuButton.accessibilityLabel = L("menu")
    menuButton.addTarget(self, action: #selector(showMenu), for: .touchUpInside)

    let bar = UIStackView(arrangedSubviews: [back, address, tabButton, menuButton])
    bar.spacing = 8
    bar.alignment = .center
    for button in [back, tabButton, menuButton] {
      button.tintColor = .white
      button.widthAnchor.constraint(equalToConstant: 34).isActive = true
    }

    for sub in [bar, progress, stage] {
      sub.translatesAutoresizingMaskIntoConstraints = false
      view.addSubview(sub)
    }
    let safe = view.safeAreaLayoutGuide
    NSLayoutConstraint.activate([
      bar.topAnchor.constraint(equalTo: safe.topAnchor, constant: 4),
      bar.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: 8),
      bar.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -8),
      bar.heightAnchor.constraint(equalToConstant: 40),
      progress.topAnchor.constraint(equalTo: bar.bottomAnchor, constant: 4),
      progress.leadingAnchor.constraint(equalTo: view.leadingAnchor),
      progress.trailingAnchor.constraint(equalTo: view.trailingAnchor),
      stage.topAnchor.constraint(equalTo: progress.bottomAnchor),
      stage.leadingAnchor.constraint(equalTo: safe.leadingAnchor),
      stage.trailingAnchor.constraint(equalTo: safe.trailingAnchor),
      stage.bottomAnchor.constraint(equalTo: view.keyboardLayoutGuide.topAnchor),
    ])
  }

  // MARK: onglets

  private func newTab(_ url: URL?) {
    let tab = Tab()
    tab.url = url
    tabs.append(tab)
    show(tabs.count - 1)
  }

  private func makeWeb(_ tab: Tab, _ configuration: WKWebViewConfiguration) -> WKWebView {
    let web = WKWebView(frame: .zero, configuration: configuration)
    web.navigationDelegate = self
    web.uiDelegate = self
    web.allowsBackForwardNavigationGestures = true
    tab.web = web
    // L'adresse et le titre suivent aussi les changements sans rechargement (pushState).
    tab.observations = [
      web.observe(\.url) { [weak self, weak tab] web, _ in
        guard let url = web.url else { return }
        tab?.url = url
        self?.refresh()
      },
      web.observe(\.title) { [weak tab] web, _ in
        if let title = web.title, !title.isEmpty { tab?.title = title }
      },
    ]
    return web
  }

  /// Recrée la vue web d'un onglet en veille ou restauré.
  @discardableResult
  private func wake(_ tab: Tab) -> WKWebView {
    if let web = tab.web { return web }
    let configuration = WKWebViewConfiguration()
    configuration.allowsInlineMediaPlayback = true
    let web = makeWeb(tab, configuration)
    if let state = tab.state {
      web.interactionState = state
    } else if let url = tab.url, isWeb(url) {
      web.load(URLRequest(url: url))
    } else {
      loadHome(web)
    }
    tab.state = nil
    return web
  }

  private func owner(of web: WKWebView) -> Tab? {
    tabs.first { $0.web === web }
  }

  private func isVisible(_ web: WKWebView) -> Bool {
    current < tabs.count && tabs[current].web === web
  }

  private func show(_ index: Int) {
    if current < tabs.count { tabs[current].used = Date() }
    current = index
    let tab = tabs[index]
    let web = wake(tab)
    tab.used = Date()
    stage.subviews.forEach { $0.removeFromSuperview() }
    web.frame = stage.bounds
    web.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    stage.addSubview(web)
    observation = web.observe(\.estimatedProgress, options: [.initial, .new]) { [weak self] web, _ in
      self?.progress.progress = Float(web.estimatedProgress)
      self?.progress.isHidden = web.estimatedProgress >= 1 || web.estimatedProgress <= 0
    }
    address.resignFirstResponder()
    refresh()
    saveSession()
    limitLive()
  }

  private func closeTab(_ index: Int) {
    guard index < tabs.count else { return }
    let shown = tabs[current]
    let tab = tabs.remove(at: index)
    for other in tabs where other.opener === tab {
      other.opener = nil
      other.linked = false
    }
    tab.observations = []
    tab.web?.removeFromSuperview()
    tab.web = nil
    if current > index { current -= 1 }
    if tabs.isEmpty {
      current = 0
      newTab(nil)
    } else if tab === shown {
      // La fermeture d'une fenêtre ouverte par un site ramène à ce site.
      current = min(current, tabs.count - 1)
      show(tabs.firstIndex { $0 === tab.opener } ?? current)
    } else {
      refresh()
      saveSession()
    }
  }

  // MARK: mémoire

  private func needed(_ tab: Tab) -> Bool {
    if current < tabs.count && tabs[current] === tab { return true }
    if tab.linked || tabs.contains(where: { $0.opener === tab && $0.linked }) { return true }
    return downloads.values.contains { $0.download.webView != nil && $0.download.webView === tab.web }
  }

  /// Libère les onglets cachés les plus anciens au-delà du nombre maximal gardé en mémoire.
  private func limitLive() {
    let hidden = tabs.enumerated()
      .filter { $0.offset != current && $0.element.web != nil }
      .map { $0.element }
      .sorted { $0.used > $1.used }
    hidden.dropFirst(maxLive - 1).forEach(suspend)
  }

  private func suspendHidden(_ idle: TimeInterval) {
    let now = Date()
    for tab in tabs where tab.web != nil && now.timeIntervalSince(tab.used) >= idle { suspend(tab) }
  }

  /// Ne coupe ni un son en cours, ni la caméra ou le micro, et ne perd pas une saisie.
  private func suspend(_ tab: Tab) {
    guard let web = tab.web, !needed(tab),
          web.cameraCaptureState == WKMediaCaptureState.none,
          web.microphoneCaptureState == WKMediaCaptureState.none else { return }
    let used = tab.used
    web.requestMediaPlaybackState { [weak self] playback in
      guard playback != .playing else { return }
      web.evaluateJavaScript(busyScript) { result, _ in
        guard let self = self, (result as? Bool) == false, tab.web === web, tab.used == used,
              self.tabs.contains(where: { $0 === tab }), !self.needed(tab) else { return }
        tab.state = web.interactionState
        tab.observations = []
        web.removeFromSuperview()
        tab.web = nil
      }
    }
  }

  private func loadHome(_ web: WKWebView) {
    guard let file = homeFile, var parts = URLComponents(url: file, resolvingAgainstBaseURL: false) else { return }
    parts.fragment = "lang=\(appLanguage)&engine=\(engines[engine].key)"
    web.loadFileURL(parts.url ?? file, allowingReadAccessTo: file)
  }

  private func isWeb(_ url: URL) -> Bool {
    let scheme = url.scheme?.lowercased()
    return scheme == "http" || scheme == "https"
  }

  private func refresh() {
    guard current < tabs.count else { return }
    tabButton.setTitle("\(tabs.count)", for: .normal)
    if !address.isFirstResponder {
      address.text = tabs[current].url.map { isWeb($0) ? $0.absoluteString : "" } ?? ""
    }
  }

  @objc private func saveSession() {
    store.set(tabs.map { $0.url.map { isWeb($0) ? $0.absoluteString : "" } ?? "" }, forKey: "session")
    store.set(tabs.map { $0.url.map { isWeb($0) } == true ? $0.title : "" }, forKey: "titles")
    store.set(current, forKey: "current")
  }

  // MARK: navigation

  func textFieldShouldReturn(_ field: UITextField) -> Bool {
    let text = (field.text ?? "").trimmingCharacters(in: .whitespaces)
    field.resignFirstResponder()
    if text.isEmpty { return true }
    let lower = text.lowercased()
    var target: URL?
    if lower.hasPrefix("http://") || lower.hasPrefix("https://") {
      target = URL(string: text)
    } else if text.range(of: "^(?i)(localhost|[0-9]{1,3}(\\.[0-9]{1,3}){3})(:[0-9]+)?([/?#]\\S*)?$",
                         options: .regularExpression) != nil {
      target = URL(string: "http://" + text)
    } else if text.range(of: "^[^\\s/?#@]+\\.\\p{L}{2,}(:[0-9]+)?([/?#]\\S*)?$", options: .regularExpression) != nil {
      target = URL(string: "https://" + text)
    }
    if target == nil {
      var allowed = CharacterSet()
      allowed.insert(charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~")
      target = URL(string: engines[engine].search + (text.addingPercentEncoding(withAllowedCharacters: allowed) ?? ""))
    }
    if let target = target { visible.load(URLRequest(url: target)) }
    return true
  }

  /// Schémas confiés à d'autres applications, seulement sur un lien touché par l'utilisateur.
  private func openExternal(_ url: URL, _ action: WKNavigationAction) -> Bool {
    guard ["mailto", "tel", "sms"].contains(url.scheme?.lowercased() ?? "") else { return false }
    if action.navigationType == .linkActivated { UIApplication.shared.open(url) }
    return true
  }

  func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction, preferences: WKWebpagePreferences,
               decisionHandler: @escaping (WKNavigationActionPolicy, WKWebpagePreferences) -> Void) {
    preferences.preferredContentMode = owner(of: webView)?.desktop == true ? .desktop : .recommended
    guard let url = action.request.url, let scheme = url.scheme?.lowercased() else {
      return decisionHandler(.cancel, preferences)
    }
    if openExternal(url, action) { return decisionHandler(.cancel, preferences) }
    switch scheme {
    case "http", "https", "blob", "data":
      decisionHandler(action.shouldPerformDownload ? .download : .allow, preferences)
    case "about":
      decisionHandler(.allow, preferences)
    case "file":
      // Seule la page d'accueil embarquée est autorisée.
      decisionHandler(url.path == homeFile?.path ? .allow : .cancel, preferences)
    default:
      decisionHandler(.cancel, preferences)
    }
  }

  func webView(_ webView: WKWebView, decidePolicyFor response: WKNavigationResponse,
               decisionHandler: @escaping (WKNavigationResponsePolicy) -> Void) {
    let header = (response.response as? HTTPURLResponse)?.value(forHTTPHeaderField: "Content-Disposition")
    let attachment = header?.lowercased().hasPrefix("attachment") == true
    decisionHandler(response.isForMainFrame && (attachment || !response.canShowMIMEType) ? .download : .allow)
  }

  func webView(_ webView: WKWebView, navigationAction: WKNavigationAction, didBecome download: WKDownload) {
    track(download)
  }

  func webView(_ webView: WKWebView, navigationResponse: WKNavigationResponse, didBecome download: WKDownload) {
    track(download)
  }

  func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
    guard let tab = owner(of: webView) else { return }
    if let title = webView.title { tab.title = title }
    if let url = webView.url, isWeb(url) { remember("history", url.absoluteString, webView.title, max: 500) }
    if tab.popup {
      webView.evaluateJavaScript("!!window.opener") { [weak tab] result, _ in tab?.linked = (result as? Bool) == true }
    }
    refresh()
    saveSession()
  }

  func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
    let failure = error as NSError
    // Annulation volontaire, ou navigation devenue un téléchargement.
    if failure.code == NSURLErrorCancelled || (failure.domain == "WebKitErrorDomain" && failure.code == 102) { return }
    guard isVisible(webView) else { return }
    let tls = failure.domain == NSURLErrorDomain && (-1206 ... -1200).contains(failure.code)
    notice(tls ? L("insecure") : L("loadfail") + "\n" + failure.localizedDescription)
  }

  /// iOS a arrêté le processus de la page (mémoire) : sans rechargement, l'onglet reste blanc.
  func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
    guard let tab = owner(of: webView) else { return }
    tab.linked = false
    if !isVisible(webView) {
      tab.observations = []
      webView.removeFromSuperview()
      tab.web = nil
      return
    }
    // Une page qui fait tomber son processus en boucle est remplacée par l'accueil.
    if Date().timeIntervalSince(tab.crashed) < 15 {
      loadHome(webView)
    } else if let url = tab.url, isWeb(url) {
      webView.load(URLRequest(url: url))
    } else {
      loadHome(webView)
    }
    tab.crashed = Date()
  }

  // MARK: fenêtres et boîtes de dialogue des sites

  func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
               for action: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
    if let url = action.request.url, openExternal(url, action) { return nil }
    let child = Tab()
    child.popup = true
    child.linked = true
    child.opener = owner(of: webView)
    child.desktop = child.opener?.desktop ?? false
    // WebKit charge lui-même l'adresse dans la vue créée avec sa configuration.
    let web = makeWeb(child, configuration)
    tabs.append(child)
    show(tabs.count - 1)
    return web
  }

  func webViewDidClose(_ webView: WKWebView) {
    if let index = tabs.firstIndex(where: { $0.web === webView }), tabs[index].popup { closeTab(index) }
  }

  /// Vrai si la boîte a pu être affichée. Sinon l'appelant doit répondre lui-même à la page.
  private func ask(_ webView: WKWebView, _ alert: UIAlertController) -> Bool {
    guard isVisible(webView), presentedViewController == nil, view.window != nil else { return false }
    present(alert, animated: true)
    return true
  }

  func webView(_ webView: WKWebView, runJavaScriptAlertPanelWithMessage message: String,
               initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping () -> Void) {
    let alert = UIAlertController(title: frame.securityOrigin.host, message: message, preferredStyle: .alert)
    alert.addAction(UIAlertAction(title: L("ok"), style: .default) { _ in completionHandler() })
    if !ask(webView, alert) { completionHandler() }
  }

  func webView(_ webView: WKWebView, runJavaScriptConfirmPanelWithMessage message: String,
               initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping (Bool) -> Void) {
    let alert = UIAlertController(title: frame.securityOrigin.host, message: message, preferredStyle: .alert)
    alert.addAction(UIAlertAction(title: L("cancel"), style: .cancel) { _ in completionHandler(false) })
    alert.addAction(UIAlertAction(title: L("ok"), style: .default) { _ in completionHandler(true) })
    if !ask(webView, alert) { completionHandler(false) }
  }

  func webView(_ webView: WKWebView, runJavaScriptTextInputPanelWithPrompt prompt: String, defaultText: String?,
               initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping (String?) -> Void) {
    let alert = UIAlertController(title: frame.securityOrigin.host, message: prompt, preferredStyle: .alert)
    alert.addTextField { $0.text = defaultText }
    alert.addAction(UIAlertAction(title: L("cancel"), style: .cancel) { _ in completionHandler(nil) })
    alert.addAction(UIAlertAction(title: L("ok"), style: .default) { [weak alert] _ in
      completionHandler(alert?.textFields?.first?.text ?? "")
    })
    if !ask(webView, alert) { completionHandler(nil) }
  }

  private func notice(_ message: String) {
    guard presentedViewController == nil else { return }
    let alert = UIAlertController(title: nil, message: message, preferredStyle: .alert)
    alert.addAction(UIAlertAction(title: L("ok"), style: .cancel))
    present(alert, animated: true)
  }

  // MARK: téléchargements

  private func track(_ download: WKDownload) {
    download.delegate = self
    downloads[ObjectIdentifier(download)] = (download, nil)
  }

  func download(_ download: WKDownload, decideDestinationUsing response: URLResponse, suggestedFilename: String,
                completionHandler: @escaping (URL?) -> Void) {
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
    do {
      try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    } catch {
      downloads[ObjectIdentifier(download)] = nil
      notice(L("downloadfail"))
      return completionHandler(nil)
    }
    // Le nom vient du serveur : on n'en garde que le dernier élément.
    var name = (suggestedFilename as NSString).lastPathComponent
    if name.isEmpty || name.hasPrefix(".") || name == "/" { name = "download" }
    let file = folder.appendingPathComponent(name)
    downloads[ObjectIdentifier(download)] = (download, file)
    completionHandler(file)
  }

  /// Le fichier terminé est proposé à la feuille de partage (Fichiers, Photos, autre application).
  func downloadDidFinish(_ download: WKDownload) {
    guard let file = downloads.removeValue(forKey: ObjectIdentifier(download))?.file else { return }
    closeEmptyPopup(download)
    let share = UIActivityViewController(activityItems: [file], applicationActivities: nil)
    share.popoverPresentationController?.sourceView = menuButton
    share.popoverPresentationController?.sourceRect = menuButton.bounds
    share.completionWithItemsHandler = { _, _, _, _ in
      try? FileManager.default.removeItem(at: file.deletingLastPathComponent())
    }
    (presentedViewController ?? self).present(share, animated: true)
  }

  func download(_ download: WKDownload, didFailWithError error: Error, resumeData: Data?) {
    downloads[ObjectIdentifier(download)] = nil
    closeEmptyPopup(download)
    notice(L("downloadfail"))
  }

  /// Onglet ouvert uniquement pour lancer un téléchargement : il n'affichera jamais rien.
  private func closeEmptyPopup(_ download: WKDownload) {
    guard let web = download.webView, web.backForwardList.currentItem == nil,
          let index = tabs.firstIndex(where: { $0.web === web }), tabs[index].popup else { return }
    closeTab(index)
  }

  @objc private func goBack() {
    if visible.canGoBack { visible.goBack() } else if tabs.count > 1 { closeTab(current) }
  }

  // MARK: menus

  private func sheet(_ title: String?, anchor: UIView) -> UIAlertController {
    let sheet = UIAlertController(title: title, message: nil, preferredStyle: .actionSheet)
    sheet.popoverPresentationController?.sourceView = anchor
    sheet.popoverPresentationController?.sourceRect = anchor.bounds
    return sheet
  }

  private func add(_ sheet: UIAlertController, _ title: String, _ run: @escaping () -> Void) {
    sheet.addAction(UIAlertAction(title: title, style: .default) { _ in run() })
  }

  private func finish(_ sheet: UIAlertController) {
    sheet.addAction(UIAlertAction(title: L("cancel"), style: .cancel))
    present(sheet, animated: true)
  }

  @objc private func showTabs() {
    let list = sheet(L("tabs"), anchor: tabButton)
    for (i, tab) in tabs.enumerated() {
      let address = tab.url.map { isWeb($0) ? $0.absoluteString : "" } ?? ""
      let title = !tab.title.isEmpty ? tab.title : (address.isEmpty ? L("newtab") : address)
      // L'onglet peut avoir été fermé par sa page pendant que la liste était ouverte.
      add(list, (i == current ? "\u{25C6} " : "") + title) {
        if let index = self.tabs.firstIndex(where: { $0 === tab }) { self.show(index) }
      }
    }
    add(list, "+ " + L("newtab")) { self.newTab(nil) }
    list.addAction(UIAlertAction(title: L("close"), style: .destructive) { _ in self.closeTab(self.current) })
    finish(list)
  }

  @objc private func showMenu() {
    let menu = sheet(nil, anchor: menuButton)
    let web = visible
    let tab = tabs[current]
    add(menu, L("newtab")) { self.newTab(nil) }
    add(menu, L("reload")) { web.reload() }
    add(menu, L("forward")) { web.goForward() }
    if let url = web.url, isWeb(url) {
      add(menu, L("addbm")) { self.remember("bookmarks", url.absoluteString, web.title, max: 1000) }
      add(menu, L("share")) {
        let share = UIActivityViewController(activityItems: [url], applicationActivities: nil)
        share.popoverPresentationController?.sourceView = self.menuButton
        share.popoverPresentationController?.sourceRect = self.menuButton.bounds
        self.present(share, animated: true)
      }
    }
    add(menu, L("bookmarks")) { self.showList("bookmarks") }
    add(menu, L("history")) { self.showList("history") }
    add(menu, L("desktop")) {
      tab.desktop.toggle()
      web.reload()
    }
    add(menu, L("engine")) { self.chooseEngine() }
    add(menu, L("clear")) { self.clearData() }
    add(menu, L("updates")) { self.newTab(URL(string: releases)) }
    add(menu, L("about")) { self.about() }
    finish(menu)
  }

  private func chooseEngine() {
    let list = sheet(L("engine"), anchor: menuButton)
    for (i, item) in engines.enumerated() {
      add(list, (i == engine ? "\u{25C6} " : "") + item.name) {
        self.store.set(i, forKey: "engine")
        if let url = self.visible.url, url.isFileURL { self.loadHome(self.visible) }
      }
    }
    finish(list)
  }

  private func clearData() {
    let ask = sheet(L("clear"), anchor: menuButton)
    ask.addAction(UIAlertAction(title: L("remove"), style: .destructive) { _ in
      self.store.removeObject(forKey: "history")
      self.tabs.forEach { $0.state = nil }
      WKWebsiteDataStore.default().removeData(ofTypes: WKWebsiteDataStore.allWebsiteDataTypes(),
                                              modifiedSince: .distantPast) {}
    })
    finish(ask)
  }

  private func about() {
    let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
    let alert = UIAlertController(title: "RustNav " + version,
                                  message: L("local") + "\n\nTanox9090 \u{2014} MIT\ngithub.com/Tanox9090v2/RustNav",
                                  preferredStyle: .alert)
    alert.addAction(UIAlertAction(title: L("close"), style: .cancel))
    present(alert, animated: true)
  }

  // MARK: favoris et historique

  private func entries(_ key: String) -> [Entry] {
    guard let data = store.data(forKey: key) else { return [] }
    return (try? JSONDecoder().decode([Entry].self, from: data)) ?? []
  }

  private func save(_ key: String, _ items: [Entry]) {
    store.set(try? JSONEncoder().encode(items), forKey: key)
  }

  /// Ajoute en tête d'une liste, sans doublon.
  private func remember(_ key: String, _ url: String, _ title: String?, max: Int) {
    var items = entries(key).filter { $0.url != url }
    items.insert(Entry(url: url, title: (title?.isEmpty == false) ? title! : url), at: 0)
    save(key, Array(items.prefix(max)))
  }

  private func showList(_ key: String) {
    let list = ListController(entries: entries(key))
    list.title = L(key)
    list.open = { [weak self] entry in
      if let url = URL(string: entry.url) { self?.visible.load(URLRequest(url: url)) }
    }
    list.changed = { [weak self] items in self?.save(key, items) }
    present(UINavigationController(rootViewController: list), animated: true)
  }
}

/// Liste des favoris ou de l'historique : toucher pour ouvrir, balayer pour supprimer.
final class ListController: UITableViewController {
  private var entries: [Entry]
  var open: ((Entry) -> Void)?
  var changed: (([Entry]) -> Void)?

  init(entries: [Entry]) {
    self.entries = entries
    super.init(style: .plain)
  }

  required init?(coder: NSCoder) { fatalError("init(coder:) inutilisé") }

  override func viewDidLoad() {
    super.viewDidLoad()
    navigationItem.rightBarButtonItem = UIBarButtonItem(title: L("close"), style: .done, target: self, action: #selector(close))
    if entries.isEmpty {
      let label = UILabel()
      label.text = L("empty")
      label.textAlignment = .center
      label.textColor = .secondaryLabel
      tableView.backgroundView = label
    }
  }

  @objc private func close() { dismiss(animated: true) }

  override func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int { entries.count }

  override func tableView(_ tableView: UITableView, cellForRowAt path: IndexPath) -> UITableViewCell {
    let cell = UITableViewCell(style: .subtitle, reuseIdentifier: nil)
    cell.textLabel?.text = entries[path.row].title
    cell.detailTextLabel?.text = entries[path.row].url
    cell.detailTextLabel?.textColor = .secondaryLabel
    return cell
  }

  override func tableView(_ tableView: UITableView, didSelectRowAt path: IndexPath) {
    let entry = entries[path.row]
    dismiss(animated: true) { self.open?(entry) }
  }

  override func tableView(_ tableView: UITableView, commit style: UITableViewCell.EditingStyle, forRowAt path: IndexPath) {
    guard style == .delete else { return }
    entries.remove(at: path.row)
    tableView.deleteRows(at: [path], with: .automatic)
    changed?(entries)
  }
}
