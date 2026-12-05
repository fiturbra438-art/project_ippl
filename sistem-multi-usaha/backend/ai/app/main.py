import logging

from fastapi import Depends, FastAPI, HTTPException, Request
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import JSONResponse
from sqlalchemy import text
from sqlalchemy.orm import Session

from app.config import APP_ENV, CORS_ORIGIN, JWT_SECRET
from app.database import get_db
from app.routers import chat, forecast, laporan, portofolio

logger = logging.getLogger(__name__)

IS_PRODUCTION = APP_ENV == "production"

allowed_origins = [origin.strip() for origin in CORS_ORIGIN.split(",") if origin.strip()]

if IS_PRODUCTION:
    if len(JWT_SECRET) < 32:
        raise RuntimeError(
            "JWT_SECRET terlalu pendek untuk mode production (minimal 32 karakter)."
        )
    if not allowed_origins or "*" in allowed_origins:
        raise RuntimeError(
            "CORS_ORIGIN tidak boleh kosong atau wildcard ('*') pada mode production."
        )

app = FastAPI(
    title="Sistem Manajemen Multi-Usaha - AI Service",
    description="Microservice AI untuk chatbot, forecasting, anomali, dan portofolio.",
    version="1.0.0",
    docs_url=None if IS_PRODUCTION else "/docs",
    redoc_url=None if IS_PRODUCTION else "/redoc",
    openapi_url=None if IS_PRODUCTION else "/openapi.json",
)

app.add_middleware(
    CORSMiddleware,
    allow_origins=allowed_origins if allowed_origins else ["*"],
    allow_credentials=True if allowed_origins and "*" not in allowed_origins else False,
    allow_methods=["*"],
    allow_headers=["*"],
)


@app.middleware("http")
async def security_headers_middleware(request: Request, call_next):
    response = await call_next(request)
    response.headers.setdefault("X-Content-Type-Options", "nosniff")
    response.headers.setdefault("X-Frame-Options", "DENY")
    response.headers.setdefault("Referrer-Policy", "no-referrer")
    return response


@app.exception_handler(HTTPException)
async def http_exception_handler(_: Request, exc: HTTPException):
    return JSONResponse(
        status_code=exc.status_code,
        content={"status": "error", "message": str(exc.detail), "data": None},
    )


@app.exception_handler(Exception)
async def unhandled_exception_handler(request: Request, exc: Exception):
    logger.exception(
        "Unhandled exception on %s %s", request.method, request.url.path, exc_info=exc
    )
    return JSONResponse(
        status_code=500,
        content={
            "status": "error",
            "message": "Terjadi kesalahan internal pada layanan AI.",
            "data": None,
        },
    )


@app.get("/")
def root():
    return {"message": "Selamat datang di Multi-Usaha AI Service"}


@app.get("/health")
def health(db: Session = Depends(get_db)):
    db.execute(text("SELECT 1"))
    return {"status": "ok", "database": "terhubung"}


app.include_router(chat.router, prefix="/api/ai", tags=["AI Chat"])
app.include_router(chat.router, prefix="/ai", tags=["AI Chat"])
app.include_router(forecast.router, prefix="/api/ai", tags=["AI Forecasting"])
app.include_router(laporan.router, prefix="/api/ai", tags=["AI Anomali"])
app.include_router(portofolio.router, prefix="/api/ai", tags=["AI Portofolio"])
