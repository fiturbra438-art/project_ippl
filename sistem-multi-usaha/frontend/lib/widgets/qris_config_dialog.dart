import 'dart:async';
import 'dart:convert';
import 'package:flutter/material.dart';
import 'package:image_picker/image_picker.dart';
import '../models/qris_models.dart';
import '../services/api_service.dart';
import '../theme/app_theme.dart';
import 'qris_quick_charge_dialog.dart';

class QrisConfigDialog extends StatefulWidget {
  final int unitId;
  final String unitName;

  const QrisConfigDialog({
    super.key,
    required this.unitId,
    required this.unitName,
  });

  @override
  State<QrisConfigDialog> createState() => _QrisConfigDialogState();
}

class _QrisConfigDialogState extends State<QrisConfigDialog> {
  final _qrisCtrl = TextEditingController();
  final _phoneCtrl = TextEditingController();
  final _otpCtrl = TextEditingController();
  final _emailCtrl = TextEditingController();
  final _passwordCtrl = TextEditingController();
  int _pollIntervalSecs = 6;

  UnitQrisConfigModel? _config;
  final _imagePicker = ImagePicker();
  bool _isLoading = true;
  bool _isSaving = false;
  bool _isUploadingImage = false;
  bool _isLoggingInEmail = false;
  bool _isRequestingOtp = false;
  bool _isVerifyingOtp = false;
  bool _isDisconnecting = false;
  bool _showManualQrisField = false;
  bool _useEmailLogin = true;
  bool _obscurePassword = true;
  String? _errorMsg;
  String? _successMsg;
  int _otpCooldown = 0;
  Timer? _cooldownTimer;

  @override
  void initState() {
    super.initState();
    _loadConfig();
  }

  @override
  void dispose() {
    _cooldownTimer?.cancel();
    _qrisCtrl.dispose();
    _phoneCtrl.dispose();
    _otpCtrl.dispose();
    _emailCtrl.dispose();
    _passwordCtrl.dispose();
    super.dispose();
  }

  void _startCooldown(int seconds) {
    _cooldownTimer?.cancel();
    setState(() => _otpCooldown = seconds);
    _cooldownTimer = Timer.periodic(const Duration(seconds: 1), (t) {
      if (!mounted) {
        t.cancel();
        return;
      }
      if (_otpCooldown <= 1) {
        t.cancel();
        setState(() => _otpCooldown = 0);
      } else {
        setState(() => _otpCooldown--);
      }
    });
  }

  Future<void> _loadConfig() async {
    setState(() {
      _isLoading = true;
      _errorMsg = null;
    });
    final res = await ApiService.get('/usaha/${widget.unitId}/qris-config');
    if (!mounted) return;
    if (res != null && res['status'] == 'success' && res['data'] != null) {
      final cfg = UnitQrisConfigModel.fromJson(
        Map<String, dynamic>.from(res['data'] as Map),
      );
      setState(() {
        _config = cfg;
        _pollIntervalSecs = cfg.pollIntervalSecs.clamp(5, 60);
        _isLoading = false;
      });
    } else {
      setState(() {
        _errorMsg = res?['message'] as String? ?? 'Gagal memuat konfigurasi QRIS.';
        _isLoading = false;
      });
    }
  }

  Future<void> _saveConfig() async {
    final qrisText = _qrisCtrl.text.trim();
    final phoneText = _phoneCtrl.text.trim();

    if (qrisText.isEmpty && phoneText.isEmpty && _config == null) {
      setState(() {
        _errorMsg = 'Isi minimal string QRIS statis atau nomor HP GoBiz.';
      });
      return;
    }

    setState(() {
      _isSaving = true;
      _errorMsg = null;
      _successMsg = null;
    });

    final body = <String, dynamic>{
      'poll_interval_secs': _pollIntervalSecs,
    };
    if (qrisText.isNotEmpty) body['qris_static_string'] = qrisText;
    if (phoneText.isNotEmpty) body['gobiz_phone'] = phoneText;

    final res = await ApiService.put('/usaha/${widget.unitId}/qris-config', body);
    if (!mounted) return;

    if (res != null && res['status'] == 'success' && res['data'] != null) {
      setState(() {
        _config = UnitQrisConfigModel.fromJson(
          Map<String, dynamic>.from(res['data'] as Map),
        );
        _qrisCtrl.clear();
        _phoneCtrl.clear();
        _successMsg = res['message'] as String? ?? 'Konfigurasi QRIS berhasil disimpan.';
        _isSaving = false;
      });
    } else {
      setState(() {
        _errorMsg = res?['message'] as String? ?? 'Gagal menyimpan konfigurasi QRIS.';
        _isSaving = false;
      });
    }
  }

  Future<void> _pickAndUploadQrisImage() async {
    setState(() {
      _errorMsg = null;
      _successMsg = null;
    });
    try {
      final picked = await _imagePicker.pickImage(
        source: ImageSource.gallery,
        maxWidth: 1600,
        maxHeight: 1600,
        imageQuality: 95,
      );
      if (picked == null || !mounted) return;

      final bytes = await picked.readAsBytes();
      if (!mounted) return;
      if (bytes.isEmpty) {
        setState(() => _errorMsg = 'File gambar QRIS kosong.');
        return;
      }
      if (bytes.length > 6 * 1024 * 1024) {
        setState(() => _errorMsg = 'Ukuran gambar terlalu besar (maksimal 6 MB).');
        return;
      }

      setState(() => _isUploadingImage = true);

      final res = await ApiService.post(
        '/usaha/${widget.unitId}/qris-config/upload-image',
        {'image_base64': base64Encode(bytes)},
        timeout: const Duration(seconds: 30),
      );
      if (!mounted) return;

      if (res != null && res['status'] == 'success' && res['data'] != null) {
        setState(() {
          _config = UnitQrisConfigModel.fromJson(
            Map<String, dynamic>.from(res['data'] as Map),
          );
          _qrisCtrl.clear();
          _successMsg = res['message'] as String? ?? 'QRIS berhasil dibaca dari gambar & disimpan!';
          _isUploadingImage = false;
        });
      } else {
        setState(() {
          _errorMsg = res?['message'] as String? ?? 'Gagal membaca QRIS dari gambar.';
          _isUploadingImage = false;
        });
      }
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _errorMsg = 'Gagal memilih/mengunggah gambar QRIS: $e';
        _isUploadingImage = false;
      });
    }
  }

  Future<void> _requestOtp() async {
    // Jika user baru mengetik nomor HP tapi belum klik Simpan, simpan dulu otomatis
    if (_phoneCtrl.text.trim().isNotEmpty || _qrisCtrl.text.trim().isNotEmpty) {
      await _saveConfig();
      if (_errorMsg != null || !mounted) return;
    }

    setState(() {
      _isRequestingOtp = true;
      _errorMsg = null;
      _successMsg = null;
    });

    final res = await ApiService.post(
      '/usaha/${widget.unitId}/qris-config/request-otp',
      {},
      timeout: const Duration(seconds: 25),
    );
    if (!mounted) return;

    if (res != null && res['status'] == 'success') {
      if (res['data'] != null) {
        _config = UnitQrisConfigModel.fromJson(
          Map<String, dynamic>.from(res['data'] as Map),
        );
      }
      _startCooldown(60);
      setState(() {
        _successMsg = res['message'] as String? ?? 'Kode OTP SMS berhasil dikirim.';
        _isRequestingOtp = false;
      });
    } else {
      setState(() {
        _errorMsg = res?['message'] as String? ?? 'Gagal mengirim OTP ke GoBiz.';
        _isRequestingOtp = false;
      });
    }
  }

  Future<void> _verifyOtp() async {
    final otp = _otpCtrl.text.trim();
    if (otp.isEmpty) {
      setState(() => _errorMsg = 'Masukkan kode OTP yang diterima melalui SMS.');
      return;
    }

    setState(() {
      _isVerifyingOtp = true;
      _errorMsg = null;
      _successMsg = null;
    });

    final res = await ApiService.post(
      '/usaha/${widget.unitId}/qris-config/verify-otp',
      {'otp_code': otp},
      timeout: const Duration(seconds: 25),
    );
    if (!mounted) return;

    if (res != null && res['status'] == 'success') {
      if (res['data'] != null) {
        _config = UnitQrisConfigModel.fromJson(
          Map<String, dynamic>.from(res['data'] as Map),
        );
      }
      _otpCtrl.clear();
      setState(() {
        _successMsg = res['message'] as String? ?? 'Akun GoBiz berhasil terhubung!';
        _isVerifyingOtp = false;
      });
    } else {
      setState(() {
        _errorMsg = res?['message'] as String? ?? 'Verifikasi OTP gagal.';
        _isVerifyingOtp = false;
      });
    }
  }

  Future<void> _loginWithEmail() async {
    final email = _emailCtrl.text.trim();
    final password = _passwordCtrl.text;
    if (email.isEmpty || !email.contains('@')) {
      setState(() => _errorMsg = 'Masukkan email akun GoBiz yang valid.');
      return;
    }
    if (password.isEmpty) {
      setState(() => _errorMsg = 'Masukkan password akun GoBiz.');
      return;
    }

    setState(() {
      _isLoggingInEmail = true;
      _errorMsg = null;
      _successMsg = null;
    });

    final res = await ApiService.post(
      '/usaha/${widget.unitId}/qris-config/login-email',
      {'email': email, 'password': password},
      timeout: const Duration(seconds: 25),
    );
    if (!mounted) return;

    if (res != null && res['status'] == 'success') {
      if (res['data'] != null) {
        _config = UnitQrisConfigModel.fromJson(
          Map<String, dynamic>.from(res['data'] as Map),
        );
      }
      _passwordCtrl.clear();
      setState(() {
        _successMsg = res['message'] as String? ?? 'Akun GoBiz berhasil terhubung!';
        _isLoggingInEmail = false;
      });
    } else {
      setState(() {
        _errorMsg = res?['message'] as String? ?? 'Login GoBiz via Email gagal.';
        _isLoggingInEmail = false;
      });
    }
  }

  Future<void> _disconnect() async {
    setState(() {
      _isDisconnecting = true;
      _errorMsg = null;
      _successMsg = null;
    });

    final res = await ApiService.delete('/usaha/${widget.unitId}/qris-config/disconnect');
    if (!mounted) return;

    if (res != null && res['status'] == 'success') {
      if (res['data'] != null) {
        _config = UnitQrisConfigModel.fromJson(
          Map<String, dynamic>.from(res['data'] as Map),
        );
      }
      setState(() {
        _successMsg = res['message'] as String? ?? 'Koneksi GoBiz berhasil diputuskan.';
        _isDisconnecting = false;
      });
    } else {
      setState(() {
        _errorMsg = res?['message'] as String? ?? 'Gagal memutuskan koneksi GoBiz.';
        _isDisconnecting = false;
      });
    }
  }

  Widget _buildStatusBadge(UnitQrisConfigModel cfg) {
    Color bg;
    Color fg;
    IconData icon;
    String label;

    if (cfg.isConnected) {
      bg = AppTheme.lightGreenBg;
      fg = AppTheme.accentGreen;
      icon = Icons.verified_rounded;
      label = 'Terhubung • ${cfg.gobizMerchantName ?? "Merchant"} (${cfg.gobizMerchantId})';
    } else if (cfg.isOtpPending) {
      bg = const Color(0xFFFEF3C7);
      fg = const Color(0xFFB45309);
      icon = Icons.sms_outlined;
      label = 'Menunggu Verifikasi OTP SMS';
    } else if (cfg.isExpired) {
      bg = const Color(0xFFFEE2E2);
      fg = const Color(0xFFDC2626);
      icon = Icons.warning_amber_rounded;
      label = 'Sesi GoBiz Kedaluwarsa — Perlu Login OTP Ulang';
    } else {
      bg = const Color(0xFFF1F5F9);
      fg = AppTheme.textSecondary;
      icon = Icons.link_off_rounded;
      label = 'Akun GoBiz Belum Terhubung';
    }

    return Container(
      width: double.infinity,
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
      decoration: BoxDecoration(
        color: bg,
        borderRadius: BorderRadius.circular(10),
      ),
      child: Row(
        children: [
          Icon(icon, color: fg, size: 18),
          const SizedBox(width: 8),
          Expanded(
            child: Text(
              label,
              style: TextStyle(color: fg, fontSize: 12, fontWeight: FontWeight.w700),
            ),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
      title: Row(
        children: [
          const Icon(Icons.qr_code_2_rounded, color: AppTheme.primaryBlue),
          const SizedBox(width: 8),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                const Text(
                  'Pengaturan QRIS GoBiz',
                  style: TextStyle(fontSize: 16, fontWeight: FontWeight.bold),
                ),
                Text(
                  widget.unitName,
                  style: const TextStyle(fontSize: 12, color: AppTheme.textSecondary),
                ),
              ],
            ),
          ),
        ],
      ),
      content: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 480),
        child: SizedBox(
          width: double.maxFinite,
          child: _isLoading
              ? const Padding(
                  padding: EdgeInsets.all(32),
                  child: Center(child: CircularProgressIndicator()),
                )
              : SingleChildScrollView(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    if (_config != null) _buildStatusBadge(_config!),
                    if (_config?.mockMode == true) ...[
                      const SizedBox(height: 8),
                      Container(
                        width: double.infinity,
                        padding: const EdgeInsets.all(8),
                        decoration: BoxDecoration(
                          color: const Color(0xFFEFF6FF),
                          borderRadius: BorderRadius.circular(8),
                          border: Border.all(color: AppTheme.secondaryBlue),
                        ),
                        child: const Text(
                          'Mode Simulasi (GOBIZ_MOCK_MODE=true) aktif. Anda dapat memasukkan kode OTP sembarang untuk pengujian.',
                          style: TextStyle(fontSize: 11, color: AppTheme.primaryBlue),
                        ),
                      ),
                    ],
                    if (_config?.lastError != null && _config!.lastError!.isNotEmpty) ...[
                      const SizedBox(height: 8),
                      Container(
                        width: double.infinity,
                        padding: const EdgeInsets.all(8),
                        decoration: BoxDecoration(
                          color: const Color(0xFFFEF2F2),
                          borderRadius: BorderRadius.circular(8),
                        ),
                        child: Text(
                          'Catatan terakhir GoBiz: ${_config!.lastError}',
                          style: const TextStyle(fontSize: 11, color: Color(0xFFB91C1C)),
                        ),
                      ),
                    ],
                    if (_errorMsg != null) ...[
                      const SizedBox(height: 10),
                      Container(
                        width: double.infinity,
                        padding: const EdgeInsets.all(10),
                        decoration: BoxDecoration(
                          color: const Color(0xFFFEE2E2),
                          borderRadius: BorderRadius.circular(8),
                        ),
                        child: Text(
                          _errorMsg!,
                          style: const TextStyle(fontSize: 12, color: Color(0xFFDC2626)),
                        ),
                      ),
                    ],
                    if (_successMsg != null) ...[
                      const SizedBox(height: 10),
                      Container(
                        width: double.infinity,
                        padding: const EdgeInsets.all(10),
                        decoration: BoxDecoration(
                          color: AppTheme.lightGreenBg,
                          borderRadius: BorderRadius.circular(8),
                        ),
                        child: Text(
                          _successMsg!,
                          style: const TextStyle(
                            fontSize: 12,
                            color: AppTheme.accentGreen,
                            fontWeight: FontWeight.w600,
                          ),
                        ),
                      ),
                    ],
                    if (_config?.qrisConfigured == true) ...[
                      const SizedBox(height: 10),
                      SizedBox(
                        width: double.infinity,
                        child: ElevatedButton.icon(
                          style: ElevatedButton.styleFrom(
                            backgroundColor: AppTheme.accentGreen,
                            foregroundColor: Colors.white,
                            padding: const EdgeInsets.symmetric(vertical: 12),
                          ),
                          onPressed: () {
                            final navigator = Navigator.of(context);
                            navigator.pop();
                            showDialog<void>(
                              context: navigator.context,
                              builder: (_) => QrisQuickChargeDialog(
                                unitId: widget.unitId,
                                unitName: widget.unitName,
                              ),
                            );
                          },
                          icon: const Icon(Icons.qr_code_rounded, size: 18),
                          label: const Text(
                            'Tagih via QRIS (Tentukan Nominal)',
                            style: TextStyle(fontWeight: FontWeight.bold),
                          ),
                        ),
                      ),
                    ],
                    const SizedBox(height: 16),
                    const Text(
                      '1. Gambar QRIS Cabang (GoPay Merchant / QRIS)',
                      style: TextStyle(fontSize: 13, fontWeight: FontWeight.bold),
                    ),
                    const SizedBox(height: 4),
                    Text(
                      _config?.qrisConfigured == true
                          ? 'QRIS sudah tersimpan (${_config!.qrisPreview}). Upload gambar baru jika ingin mengganti.'
                          : 'Pilih/upload foto atau gambar QRIS (PNG/JPG) dari GoPay Merchant — sistem membaca kode QRIS secara otomatis tanpa perlu ketik.',
                      style: const TextStyle(fontSize: 11, color: AppTheme.textSecondary),
                    ),
                    const SizedBox(height: 8),
                    SizedBox(
                      width: double.infinity,
                      child: ElevatedButton.icon(
                        onPressed: (_isUploadingImage || _isSaving)
                            ? null
                            : _pickAndUploadQrisImage,
                        style: ElevatedButton.styleFrom(
                          backgroundColor: AppTheme.primaryBlue,
                          foregroundColor: Colors.white,
                          padding: const EdgeInsets.symmetric(vertical: 12),
                        ),
                        icon: _isUploadingImage
                            ? const SizedBox(
                                width: 16,
                                height: 16,
                                child: CircularProgressIndicator(
                                  strokeWidth: 2,
                                  color: Colors.white,
                                ),
                              )
                            : const Icon(Icons.upload_file_rounded, size: 18),
                        label: Text(
                          _isUploadingImage
                              ? 'Membaca QRIS dari Gambar...'
                              : (_config?.qrisConfigured == true
                                  ? 'Ganti Gambar QRIS (PNG / JPG)'
                                  : 'Upload Gambar QRIS (PNG / JPG)'),
                          style: const TextStyle(fontWeight: FontWeight.bold),
                        ),
                      ),
                    ),
                    Align(
                      alignment: Alignment.centerLeft,
                      child: TextButton.icon(
                        onPressed: () => setState(
                          () => _showManualQrisField = !_showManualQrisField,
                        ),
                        style: TextButton.styleFrom(
                          padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 2),
                          minimumSize: const Size(0, 30),
                        ),
                        icon: Icon(
                          _showManualQrisField
                              ? Icons.keyboard_arrow_up_rounded
                              : Icons.keyboard_arrow_down_rounded,
                          size: 16,
                        ),
                        label: Text(
                          _showManualQrisField
                              ? 'Sembunyikan input teks manual'
                              : 'Atau tempel teks QRIS manual (opsional)',
                          style: const TextStyle(fontSize: 11),
                        ),
                      ),
                    ),
                    if (_showManualQrisField) ...[
                      const SizedBox(height: 4),
                      TextField(
                        controller: _qrisCtrl,
                        maxLines: 3,
                        style: const TextStyle(fontSize: 12, fontFamily: 'monospace'),
                        decoration: InputDecoration(
                          hintText: '00020101021126...5802ID...6304XXXX',
                          border: OutlineInputBorder(borderRadius: BorderRadius.circular(10)),
                          isDense: true,
                        ),
                      ),
                      const SizedBox(height: 8),
                      SizedBox(
                        width: double.infinity,
                        child: OutlinedButton.icon(
                          onPressed: _isSaving ? null : _saveConfig,
                          icon: const Icon(Icons.save_outlined, size: 16),
                          label: const Text('Simpan Teks QRIS Manual'),
                        ),
                      ),
                    ],
                    const Divider(height: 24),
                    const Text(
                      '2. Hubungkan Akun GoBiz (Pemantauan Otomatis)',
                      style: TextStyle(fontSize: 13, fontWeight: FontWeight.bold),
                    ),
                    const SizedBox(height: 4),
                    const Text(
                      'Opsional — hubungkan akun GoBiz agar pembayaran QRIS otomatis terdeteksi lunas. Tanpa ini pun QRIS tetap bisa dipakai (konfirmasi manual).',
                      style: TextStyle(fontSize: 11, color: AppTheme.textSecondary),
                    ),
                    const SizedBox(height: 10),
                    Wrap(
                      spacing: 8,
                      runSpacing: 8,
                      children: [
                        ChoiceChip(
                          avatar: Icon(
                            Icons.email_outlined,
                            size: 15,
                            color: _useEmailLogin ? AppTheme.primaryBlue : AppTheme.textSecondary,
                          ),
                          label: const Text('Email & Password'),
                          selected: _useEmailLogin,
                          selectedColor: AppTheme.lightBlueBg,
                          showCheckmark: false,
                          onSelected: (_) => setState(() {
                            _useEmailLogin = true;
                            _errorMsg = null;
                          }),
                        ),
                        ChoiceChip(
                          avatar: Icon(
                            Icons.sms_outlined,
                            size: 15,
                            color: !_useEmailLogin ? AppTheme.primaryBlue : AppTheme.textSecondary,
                          ),
                          label: const Text('Nomor HP (OTP)'),
                          selected: !_useEmailLogin,
                          selectedColor: AppTheme.lightBlueBg,
                          showCheckmark: false,
                          onSelected: (_) => setState(() {
                            _useEmailLogin = false;
                            _errorMsg = null;
                          }),
                        ),
                      ],
                    ),
                    const SizedBox(height: 10),
                    if (_useEmailLogin) ...[
                      TextField(
                        controller: _emailCtrl,
                        keyboardType: TextInputType.emailAddress,
                        decoration: InputDecoration(
                          labelText: 'Email Akun GoBiz',
                          hintText: 'nama@email.com',
                          prefixIcon: const Icon(Icons.email_outlined, size: 18),
                          border: OutlineInputBorder(borderRadius: BorderRadius.circular(10)),
                          isDense: true,
                        ),
                      ),
                      const SizedBox(height: 10),
                      TextField(
                        controller: _passwordCtrl,
                        obscureText: _obscurePassword,
                        decoration: InputDecoration(
                          labelText: 'Password GoBiz',
                          prefixIcon: const Icon(Icons.lock_outline_rounded, size: 18),
                          suffixIcon: IconButton(
                            icon: Icon(
                              _obscurePassword
                                  ? Icons.visibility_off_rounded
                                  : Icons.visibility_rounded,
                              size: 18,
                            ),
                            onPressed: () =>
                                setState(() => _obscurePassword = !_obscurePassword),
                          ),
                          border: OutlineInputBorder(borderRadius: BorderRadius.circular(10)),
                          isDense: true,
                        ),
                      ),
                      const SizedBox(height: 10),
                      Wrap(
                        spacing: 8,
                        runSpacing: 8,
                        children: [
                          ElevatedButton.icon(
                            onPressed: _isLoggingInEmail ? null : _loginWithEmail,
                            style: ElevatedButton.styleFrom(
                              backgroundColor: AppTheme.accentGreen,
                              foregroundColor: Colors.white,
                              padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
                            ),
                            icon: _isLoggingInEmail
                                ? const SizedBox(
                                    width: 14,
                                    height: 14,
                                    child: CircularProgressIndicator(
                                      strokeWidth: 2,
                                      color: Colors.white,
                                    ),
                                  )
                                : const Icon(Icons.login_rounded, size: 16),
                            label: Text(
                              _isLoggingInEmail
                                  ? 'Menghubungkan GoBiz...'
                                  : 'Login & Hubungkan GoBiz',
                              style: const TextStyle(fontWeight: FontWeight.bold),
                            ),
                          ),
                          if (_config?.isConnected == true)
                            OutlinedButton.icon(
                              onPressed: _isDisconnecting ? null : _disconnect,
                              style: OutlinedButton.styleFrom(
                                foregroundColor: const Color(0xFFDC2626),
                                side: const BorderSide(color: Color(0xFFFCA5A5)),
                              ),
                              icon: const Icon(Icons.link_off_rounded, size: 16),
                              label: const Text('Putuskan'),
                            ),
                        ],
                      ),
                    ] else ...[
                      if (_config?.gobizPhoneMasked != null)
                        Padding(
                          padding: const EdgeInsets.only(bottom: 6),
                          child: Text(
                            'Nomor tersimpan: ${_config!.gobizPhoneMasked}',
                            style: const TextStyle(fontSize: 11, color: AppTheme.textSecondary),
                          ),
                        ),
                      Row(
                        children: [
                          Expanded(
                            flex: 3,
                            child: TextField(
                              controller: _phoneCtrl,
                              keyboardType: TextInputType.phone,
                              decoration: InputDecoration(
                                labelText: 'Nomor HP GoBiz',
                                hintText: '08123456789',
                                border: OutlineInputBorder(borderRadius: BorderRadius.circular(10)),
                                isDense: true,
                              ),
                            ),
                          ),
                          const SizedBox(width: 8),
                          Expanded(
                            flex: 2,
                            child: DropdownButtonFormField<int>(
                              isExpanded: true,
                              initialValue: const [5, 6, 8, 10, 15].contains(_pollIntervalSecs)
                                  ? _pollIntervalSecs
                                  : 6,
                              decoration: InputDecoration(
                                labelText: 'Poll (dtk)',
                                border: OutlineInputBorder(borderRadius: BorderRadius.circular(10)),
                                isDense: true,
                              ),
                              items: const [
                                DropdownMenuItem(value: 5, child: Text('5 dtk', overflow: TextOverflow.ellipsis)),
                                DropdownMenuItem(value: 6, child: Text('6 dtk', overflow: TextOverflow.ellipsis)),
                                DropdownMenuItem(value: 8, child: Text('8 dtk', overflow: TextOverflow.ellipsis)),
                                DropdownMenuItem(value: 10, child: Text('10 dtk', overflow: TextOverflow.ellipsis)),
                                DropdownMenuItem(value: 15, child: Text('15 dtk', overflow: TextOverflow.ellipsis)),
                              ],
                              onChanged: (v) {
                                if (v != null) setState(() => _pollIntervalSecs = v);
                              },
                            ),
                          ),
                        ],
                      ),
                      const SizedBox(height: 10),
                      Wrap(
                        spacing: 8,
                        runSpacing: 8,
                        children: [
                          ElevatedButton.icon(
                            onPressed: (_isRequestingOtp || _otpCooldown > 0) ? null : _requestOtp,
                            icon: _isRequestingOtp
                                ? const SizedBox(
                                    width: 14,
                                    height: 14,
                                    child: CircularProgressIndicator(
                                      strokeWidth: 2,
                                      color: Colors.white,
                                    ),
                                  )
                                : const Icon(Icons.sms_rounded, size: 16),
                            label: Text(
                              _otpCooldown > 0
                                  ? 'Kirim Ulang (${_otpCooldown}s)'
                                  : 'Kirim OTP',
                            ),
                          ),
                          if (_config?.isConnected == true)
                            OutlinedButton.icon(
                              onPressed: _isDisconnecting ? null : _disconnect,
                              style: OutlinedButton.styleFrom(
                                foregroundColor: const Color(0xFFDC2626),
                                side: const BorderSide(color: Color(0xFFFCA5A5)),
                              ),
                              icon: const Icon(Icons.link_off_rounded, size: 16),
                              label: const Text('Putuskan'),
                            ),
                        ],
                      ),
                      const SizedBox(height: 10),
                      Row(
                        children: [
                          Expanded(
                            child: TextField(
                              controller: _otpCtrl,
                              keyboardType: TextInputType.number,
                              decoration: InputDecoration(
                                labelText: 'Kode OTP GoBiz',
                                hintText: 'Masukkan kode OTP',
                                border: OutlineInputBorder(borderRadius: BorderRadius.circular(10)),
                                isDense: true,
                              ),
                            ),
                          ),
                          const SizedBox(width: 8),
                          ElevatedButton(
                            onPressed: _isVerifyingOtp ? null : _verifyOtp,
                            style: ElevatedButton.styleFrom(
                              backgroundColor: AppTheme.accentGreen,
                              foregroundColor: Colors.white,
                              padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 14),
                            ),
                            child: _isVerifyingOtp
                                ? const SizedBox(
                                    width: 14,
                                    height: 14,
                                    child: CircularProgressIndicator(
                                      strokeWidth: 2,
                                      color: Colors.white,
                                    ),
                                  )
                                : const Text('Verifikasi'),
                          ),
                        ],
                      ),
                    ],
                  ],
                ),
              ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Tutup'),
        ),
      ],
    );
  }
}
