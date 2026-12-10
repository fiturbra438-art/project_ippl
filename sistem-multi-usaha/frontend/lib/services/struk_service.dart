import 'package:intl/intl.dart';
import 'package:url_launcher/url_launcher.dart';
import '../providers/pos_provider.dart';

class StrukService {
  static final _currency = NumberFormat.currency(
    locale: 'id_ID',
    symbol: 'Rp ',
    decimalDigits: 0,
  );
  static final _dateFmt = DateFormat('dd/MM/yyyy HH:mm');

  /// Normalisasi nomor HP/WA Indonesia ke format internasional tanpa '+' (contoh: 0812-3456-789 -> 628123456789).
  /// Mengembalikan null jika kosong atau tidak valid.
  static String? normalizeWaPhone(String? raw) {
    if (raw == null) return null;
    final digits = raw.replaceAll(RegExp(r'[^0-9]'), '');
    if (digits.isEmpty) return null;

    String normalized;
    if (digits.startsWith('0')) {
      normalized = '62${digits.substring(1)}';
    } else if (digits.startsWith('62')) {
      normalized = digits;
    } else if (digits.startsWith('8')) {
      normalized = '62$digits';
    } else {
      normalized = digits;
    }

    if (normalized.length < 9 || normalized.length > 15) {
      return null;
    }
    return normalized;
  }

  /// Susun teks struk pembayaran rapi untuk dikirim melalui WhatsApp atau disalin ke clipboard.
  static String formatStrukPos({
    required String unitNama,
    required List<CartItem> items,
    required double subtotal,
    required double diskonPersen,
    required double nominalDiskon,
    required double total,
    required String metodeBayar,
    String? namaPelanggan,
    DateTime? waktu,
  }) {
    final now = waktu ?? DateTime.now();
    final buf = StringBuffer();
    buf.writeln('*${unitNama.isNotEmpty ? unitNama.toUpperCase() : "MULTI USAHA POS"}*');
    buf.writeln('Struk Pembayaran Digital');
    buf.writeln('Tanggal : ${_dateFmt.format(now)}');
    if (namaPelanggan != null && namaPelanggan.trim().isNotEmpty) {
      buf.writeln('Pelanggan: ${namaPelanggan.trim()}');
    }
    buf.writeln('------------------------------');
    for (final item in items) {
      buf.writeln(item.customNama);
      final showDuration = item.tipe == ItemType.rental ||
          (item.tipe == ItemType.jasa &&
              (item.durasiSewa > 1 ||
                  const ['jam', 'hari', 'minggu', 'bulan', 'sesi']
                      .contains(item.unitDurasi.toLowerCase())));
      final detailQty = showDuration
          ? '${item.kuantitas}x × ${item.durasiSewa} ${item.unitDurasi} @ ${_currency.format(item.customHarga)}'
          : '${item.kuantitas}x @ ${_currency.format(item.customHarga)}';
      buf.writeln('  $detailQty = ${_currency.format(item.subtotal)}');
      if (item.diskonNominal > 0) {
        buf.writeln('  Diskon item: -${_currency.format(item.diskonNominal)}');
      }
      if (item.catatan.trim().isNotEmpty) {
        buf.writeln('  Ket: ${item.catatan.trim()}');
      }
    }
    buf.writeln('------------------------------');
    buf.writeln('Subtotal : ${_currency.format(subtotal)}');
    if (diskonPersen > 0 && nominalDiskon > 0) {
      buf.writeln('Diskon (${diskonPersen.toInt()}%): -${_currency.format(nominalDiskon)}');
    }
    buf.writeln('*TOTAL    : ${_currency.format(total)}*');
    buf.writeln('Metode   : $metodeBayar');
    buf.writeln('Status   : LUNAS');
    buf.writeln('------------------------------');
    buf.write('Terima kasih telah berbelanja!');
    return buf.toString();
  }

  /// Susun teks struk pembayaran QRIS lunas.
  static String formatStrukQris({
    required String unitNama,
    required String paymentCode,
    required double baseAmount,
    required int uniqueCode,
    required double totalAmount,
    int? trxId,
    String? gobizTxId,
    DateTime? waktu,
  }) {
    final now = waktu ?? DateTime.now();
    final buf = StringBuffer();
    buf.writeln('*${unitNama.isNotEmpty ? unitNama.toUpperCase() : "MULTI USAHA POS"}*');
    buf.writeln('Struk Pembayaran QRIS');
    buf.writeln('Tanggal : ${_dateFmt.format(now)}');
    if (trxId != null) {
      buf.writeln('No. Trx : #$trxId');
    }
    buf.writeln('Kode    : $paymentCode');
    if (gobizTxId != null && gobizTxId.trim().isNotEmpty) {
      buf.writeln('Ref     : $gobizTxId');
    }
    buf.writeln('------------------------------');
    if (uniqueCode > 0) {
      buf.writeln('Subtotal : ${_currency.format(baseAmount)}');
      buf.writeln('Kode Unik: +Rp $uniqueCode');
    }
    buf.writeln('*TOTAL    : ${_currency.format(totalAmount)}*');
    buf.writeln('Metode   : QRIS');
    buf.writeln('Status   : LUNAS');
    buf.writeln('------------------------------');
    buf.write('Terima kasih telah berbelanja!');
    return buf.toString();
  }

  /// Bangun URL WhatsApp (`https://wa.me/62...?text=...` jika nomor diisi, atau `https://wa.me/?text=...` jika kosong).
  static Uri buildWhatsAppUri({
    String? rawPhone,
    required String text,
  }) {
    final phone = normalizeWaPhone(rawPhone);
    final encoded = Uri.encodeComponent(text);
    if (phone != null) {
      return Uri.parse('https://wa.me/$phone?text=$encoded');
    }
    return Uri.parse('https://wa.me/?text=$encoded');
  }

  static Future<bool> launchWhatsAppStruk({
    String? rawPhone,
    required String text,
  }) async {
    final uri = buildWhatsAppUri(rawPhone: rawPhone, text: text);
    try {
      return await launchUrl(uri, mode: LaunchMode.externalApplication);
    } catch (_) {
      return false;
    }
  }
}
