import 'dart:async';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

@JS('document.createElement')
external JSObject _createElement(JSString tagName);

@JS('window')
external JSObject get _window;

@JS('FileReader')
external JSFunction get _fileReaderCtor;

Future<String?> pickCsvText() {
  final completer = Completer<String?>();
  final input = _createElement('input'.toJS)
    ..['type'] = 'file'.toJS
    ..['accept'] = '.csv,text/csv'.toJS;

  var settled = false;
  late final JSFunction onFocusJs;

  void finish(String? value, {Object? error}) {
    if (settled) return;
    settled = true;
    try {
      _window.callMethod('removeEventListener'.toJS, 'focus'.toJS, onFocusJs);
    } catch (_) {}
    if (!completer.isCompleted) {
      if (error != null) {
        completer.completeError(error);
      } else {
        completer.complete(value);
      }
    }
  }

  onFocusJs = ((JSAny? _) {
    // Fallback untuk browser yang belum mendukung event 'cancel' pada <input type="file">:
    // tunggu 350ms setelah window kembali fokus; bila onChange tidak terpicu, anggap batal.
    Future<void>.delayed(const Duration(milliseconds: 350), () {
      if (!settled) {
        final files = input['files'] as JSObject?;
        final length = (files?['length'] as JSNumber?)?.toDartInt ?? 0;
        if (length == 0) {
          finish(null);
        }
      }
    });
  }).toJS;

  final onCancelJs = ((JSAny? _) {
    finish(null);
  }).toJS;

  final onChangeJs = ((JSAny? _) {
    final files = input['files'] as JSObject?;
    final length = (files?['length'] as JSNumber?)?.toDartInt ?? 0;
    if (files == null || length == 0) {
      finish(null);
      return;
    }
    final file = files.callMethod('item'.toJS, 0.toJS) as JSObject?;
    if (file == null) {
      finish(null);
      return;
    }
    final reader = _fileReaderCtor.callAsConstructor<JSObject>();
    reader['onloadend'] = ((JSAny? _) {
      final res = reader['result'];
      finish(res is JSString ? res.toDart : null);
    }).toJS;
    reader['onerror'] = ((JSAny? _) {
      finish(null, error: 'Gagal membaca file CSV.');
    }).toJS;
    reader.callMethod('readAsText'.toJS, file);
  }).toJS;

  input.callMethod('addEventListener'.toJS, 'change'.toJS, onChangeJs);
  input.callMethod('addEventListener'.toJS, 'cancel'.toJS, onCancelJs);
  _window.callMethod('addEventListener'.toJS, 'focus'.toJS, onFocusJs);
  input.callMethod('click'.toJS);

  return completer.future.timeout(
    const Duration(minutes: 2),
    onTimeout: () {
      finish(null);
      return null;
    },
  );
}
