import Foundation

/// Downloads one file with progress. All closures are called on the main thread.
final class SoundDownload: NSObject, URLSessionDownloadDelegate {
    var onProgress: (Int64) -> Void = { _ in }
    /// The file belongs to the receiver.
    var onDone: (Result<URL, Error>) -> Void = { _ in }

    /// What was received before the last download stopped, to continue from there.
    private static var received: [URL: Data] = [:]
    private let url: URL
    private var session: URLSession?
    private var task: URLSessionDownloadTask?

    init(_ url: URL) { self.url = url }

    func start() {
        let s = URLSession(configuration: .ephemeral, delegate: self, delegateQueue: .main)
        session = s
        task = Self.received.removeValue(forKey: url).map(s.downloadTask(withResumeData:)) ?? s.downloadTask(with: url)
        task?.resume()
    }

    /// Ends with `URLError.cancelled`.
    func stop() {
        task?.cancel { [url] data in DispatchQueue.main.async { Self.received[url] = data } }
    }

    func urlSession(_ s: URLSession, downloadTask: URLSessionDownloadTask, didWriteData: Int64,
                    totalBytesWritten n: Int64, totalBytesExpectedToWrite: Int64) {
        onProgress(n)
    }

    func urlSession(_ s: URLSession, downloadTask t: URLSessionDownloadTask, didFinishDownloadingTo file: URL) {
        if let r = t.response as? HTTPURLResponse, !(200..<300).contains(r.statusCode) {
            return finish(.failure(NSError(domain: "HTTP", code: r.statusCode, userInfo: [
                NSLocalizedDescriptionKey: "HTTP \(r.statusCode)",
            ])))
        }
        // The system deletes the file as soon as this returns
        let own = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        finish(Result { try FileManager.default.moveItem(at: file, to: own); return own })
    }

    func urlSession(_ s: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        guard let error else { return }
        if let d = (error as NSError).userInfo[NSURLSessionDownloadTaskResumeData] as? Data { Self.received[url] = d }
        finish(.failure(error))
    }

    private func finish(_ r: Result<URL, Error>) {
        session?.finishTasksAndInvalidate()
        onDone(r)
        onDone = { _ in }
    }
}
