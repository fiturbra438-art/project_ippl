import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:typed_data';

@JS('Blob')
external JSFunction get _blobCtor;

@JS('URL.createObjectURL')
external JSString _createObjectUrl(JSObject blob);

@JS('URL.revokeObjectURL')
external void _revokeObjectUrl(JSString url);

@JS('document.createElement')
external JSObject _createElement(JSString tagName);

@JS('document.body')
external JSObject? get _documentBody;

void downloadCsv(String filename, String content) {
  final bytes = Uint8List.fromList(utf8.encode(content));
  final options = JSObject()..['type'] = 'text/csv;charset=utf-8'.toJS;
  final blob = _blobCtor.callAsConstructor<JSObject>([bytes.toJS].toJS, options);
  final url = _createObjectUrl(blob);
  final anchor = _createElement('a'.toJS)
    ..['href'] = url
    ..['download'] = filename.toJS;
  final style = anchor['style'] as JSObject?;
  style?['display'] = 'none'.toJS;
  _documentBody?.callMethod('appendChild'.toJS, anchor);
  anchor.callMethod('click'.toJS);
  anchor.callMethod('remove'.toJS);
  _revokeObjectUrl(url);
}
