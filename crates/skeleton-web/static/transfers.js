// Authorized HTTP requests for file upload and download.
//
// XMLHttpRequest is used because it reports upload progress. The upload
// token or reconnect credential travels only in the Authorization header,
// never in the URL.

// Sends a same-origin POST to `url` with `bearer`.
//
// `body` is the File to upload, or null for a download. `size` is the
// expected byte count, used for progress when the response has no length.
// `onProgress(percent)` reports whole percentages; `onDone(status, blob)`
// runs once, with status 0 for a network error. An aborted request reports
// nothing.
export function postWithBearer(url, bearer, { body = null, size, onProgress, onDone }) {
  const request = new XMLHttpRequest();
  request.open("POST", url);
  request.setRequestHeader("Authorization", `Bearer ${bearer}`);
  request.responseType = "blob";
  let last = 0;
  (body === null ? request : request.upload).addEventListener("progress", (event) => {
    const total = event.lengthComputable ? event.total : size;
    const percent = total > 0 ? Math.min(100, Math.floor((event.loaded * 100) / total)) : 0;
    if (percent > last) {
      last = percent;
      onProgress(percent);
    }
  });
  request.addEventListener("load", () => onDone(request.status, request.response));
  request.addEventListener("error", () => onDone(0, null));
  request.send(body);
  return request;
}
