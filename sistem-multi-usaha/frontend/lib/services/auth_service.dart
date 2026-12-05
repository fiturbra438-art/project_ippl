import 'api_service.dart';
import 'token_storage.dart';

class AuthService {
  // Login Owner -> Memicu 2FA atau langsung menyimpan JWT bila 2FA nonaktif
  static Future<Map<String, dynamic>?> loginOwner(String email, String password) async {
    final res = await ApiService.post('/auth/owner/login', {
      'email': email,
      'password': password,
    });
    if (res != null && res['status'] == 'success' && res['data'] != null) {
      final token = res['data']['token'] as String?;
      if (token != null && token.isNotEmpty) {
        ApiService.authToken = token;
        await TokenStorage.store.write(token);
      }
    }
    return res;
  }

  // Verifikasi 2FA Owner -> Menerima JWT Token
  static Future<Map<String, dynamic>?> verify2FA(String email, String password, String codeOtp) async {
    final res = await ApiService.post('/auth/owner/verify-2fa', {
      'email': email,
      'password': password,
      'code_otp': codeOtp,
    });
    if (res != null && res['status'] == 'success' && res['data'] != null) {
      final token = res['data']['token'] as String?;
      if (token != null) {
        ApiService.authToken = token;
        await TokenStorage.store.write(token);
      }
    }
    return res;
  }

  // Register Owner
  static Future<Map<String, dynamic>?> registerOwner({
    required String nama,
    required String email,
    required String password,
    required String namaBisnisInduk,
  }) async {
    final res = await ApiService.post('/auth/owner/register', {
      'nama': nama,
      'email': email,
      'password': password,
      'nama_bisnis_induk': namaBisnisInduk,
    });
    if (res != null && res['status'] == 'success' && res['data'] != null) {
      final token = res['data']['token'] as String?;
      if (token != null) {
        ApiService.authToken = token;
        await TokenStorage.store.write(token);
      }
    }
    return res;
  }

  // Login Karyawan
  static Future<Map<String, dynamic>?> loginKaryawan({
    required String email,
    required String password,
    int? unitIdPilihan,
  }) async {
    final res = await ApiService.post('/auth/karyawan/login', {
      'email': email,
      'password': password,
      'unit_id_pilihan': unitIdPilihan,
    });
    if (res != null && res['status'] == 'success' && res['data'] != null) {
      final token = res['data']['token'] as String?;
      if (token != null) {
        ApiService.authToken = token;
        await TokenStorage.store.write(token);
      }
    }
    return res;
  }
}
