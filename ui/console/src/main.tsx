// SPDX-License-Identifier: Apache-2.0
// Entrada do Console de Operação do MONSTER (ADR 0008).
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import './index.css';
import App from './App';

const root = document.getElementById('root');
if (root) {
  createRoot(root).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}
